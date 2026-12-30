//! The vector store, its index and the evaluation, with a stand-in model.
//!
//! The stand-in hashes words into buckets: a bag of words, deterministic and
//! instant, needing nothing on disk. It cannot tell meaning from spelling -
//! which is not what these tests are about. They are about what is stored,
//! under which key, what is computed again and what is not, what the index
//! covers and says it covers, and whether the counting in an evaluation is
//! right. The real model is measured in `meaning.rs`.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nooma_core::eval::{EvalQuery, Evaluation, QuerySet};
use nooma_core::{Embedder, Error, LanguageAxes, Library, Model, Progress, Role};

/// Words hashed into 64 buckets, normalized. Counts every passage it reads.
struct Hashing {
    id: &'static str,
    read: Rc<Cell<usize>>,
    /// Fail on this call, counting from one.
    fail_on_call: Option<usize>,
    calls: usize,
}

impl Hashing {
    fn new(id: &'static str) -> Self {
        Self {
            id,
            read: Rc::new(Cell::new(0)),
            fail_on_call: None,
            calls: 0,
        }
    }
}

impl Model for Hashing {
    fn model_id(&self) -> &str {
        self.id
    }

    fn dimensions(&self) -> usize {
        64
    }

    fn language(&self) -> Option<&LanguageAxes> {
        None
    }
}

impl Embedder for Hashing {
    fn embed(&mut self, texts: &[&str], role: Role) -> nooma_core::Result<Vec<Vec<f32>>> {
        self.calls += 1;
        if self.fail_on_call == Some(self.calls) {
            return Err(Error::Embedding("the stand-in was told to fail".into()));
        }
        if role == Role::Passage {
            self.read.set(self.read.get() + texts.len());
        }
        Ok(texts
            .iter()
            .map(|text| {
                let mut vector = vec![0.0f32; 64];
                for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
                    let bucket = blake3::hash(word.to_lowercase().as_bytes()).as_bytes()[0] as usize % 64;
                    vector[bucket] += 1.0;
                }
                nooma_core::embed::normalize(&mut vector);
                vector
            })
            .collect())
    }
}

fn quiet() -> impl Fn(Progress) + Sync {
    |_| {}
}

struct Fixture {
    _dir: tempfile::TempDir,
    notes: PathBuf,
    store: PathBuf,
}

impl Fixture {
    /// A folder of notes, each on its own subject.
    fn new(notes: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("notes");
        for (name, text) in notes {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let store = dir.path().join("store");
        Self { notes: root, store, _dir: dir }
    }

    fn library(&self) -> Library {
        let mut library = Library::open_at(&self.store).unwrap();
        if library.sources().is_empty() {
            library.add_source(&self.notes, Vec::new()).unwrap();
        }
        library.update().unwrap();
        library
    }
}

fn notes() -> Vec<(&'static str, &'static str)> {
    vec![
        ("kettle.md", "# Kettle\n\nDescale the kettle with citric acid once a month.\n"),
        ("bicycle.md", "# Bicycle\n\nThe chain needs oil after every rainy ride.\n"),
        ("garden/tomatoes.md", "# Tomatoes\n\nWater the tomatoes in the morning, never at noon.\n"),
        ("чай.md", "# Чай\n\nЗелёный чай заваривают водой около восьмидесяти градусов.\n"),
    ]
}

/// Rewrite a file so its size or time changes for certain.
fn rewrite(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(later).unwrap();
}

#[test]
fn every_passage_is_read_once_and_kept() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");

    let first = library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(first.chunks, 4);
    assert_eq!(first.embedded, 4);
    assert_eq!(model.read.get(), 4);

    let second = library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(second.embedded, 0, "nothing changed, so nothing is read");
    assert_eq!(model.read.get(), 4);
}

/// A vector belongs to the text, not to the file: a renamed note is the same
/// passage, and computing it again would be paying twice for one answer.
#[test]
fn a_renamed_note_keeps_its_vectors() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();

    std::fs::rename(fixture.notes.join("kettle.md"), fixture.notes.join("kitchen-kettle.md")).unwrap();
    library.update().unwrap();
    let after = library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(after.embedded, 0);
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    assert_eq!(index.len(), 4);
    assert_eq!(index.behind(), 0);
    let query = model.embed(&["descale kettle"], Role::Query).unwrap().pop().unwrap();
    let hits = index.search(&query, 10).unwrap();
    assert!(hits[0].path.ends_with("kitchen-kettle.md"), "the renamed note is found under its new name");
    assert!(hits.iter().all(|hit| !hit.path.ends_with("kettle.md")), "and never under its old one");
}

#[test]
fn an_edited_note_is_read_again_and_no_other() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();

    rewrite(
        &fixture.notes.join("bicycle.md"),
        "# Bicycle\n\nThe chain wants oil after a wet ride, and the brakes a look.\n",
    );
    library.update().unwrap();
    let after = library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(after.embedded, 1);
}

/// A search over part of the library is still worth answering - the vectors
/// of a large library take an hour - as long as it says what it does not
/// cover yet.
#[test]
fn an_index_says_how_many_documents_it_does_not_cover() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    assert!(library.semantic(&Hashing::new("hash")).unwrap().is_none(), "no vectors, no index");

    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    std::fs::write(fixture.notes.join("new.md"), "# New\n\nA note written after the vectors.\n").unwrap();
    rewrite(&fixture.notes.join("bicycle.md"), "# Bicycle\n\nThe brakes squeal in the rain.\n");
    library.update().unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    assert_eq!(index.behind(), 2, "one new note and one changed");

    let query = model.embed(&["note written after"], Role::Query).unwrap().pop().unwrap();
    assert!(index.search(&query, 10).unwrap().iter().all(|hit| !hit.path.ends_with("new.md")));
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    assert_eq!(index.behind(), 0);
    assert!(index.search(&query, 1).unwrap()[0].path.ends_with("new.md"));
}

/// A deleted file can be neither opened nor shown, so it is never a result -
/// not even before the vectors are brought up to date.
#[test]
fn a_removed_document_is_not_found_before_the_vectors_catch_up() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();

    std::fs::remove_file(fixture.notes.join("bicycle.md")).unwrap();
    library.update().unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let query = model.embed(&["chain oil rainy ride"], Role::Query).unwrap().pop().unwrap();
    let hits = index.search(&query, 10).unwrap();
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().all(|hit| !hit.path.ends_with("bicycle.md")));
    assert_eq!(index.behind(), 0, "a removed document is not one the index is behind on");
}

/// Reading the index again costs a search; writing it again costs every
/// window that keeps one open a reload. An update that changed nothing
/// writes nothing.
#[test]
fn an_update_that_changes_nothing_leaves_the_index_file_alone() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    assert!(index.is_current());

    library.update_vectors(&mut model, &quiet()).unwrap();
    assert!(index.is_current(), "nothing changed, so the file was not written");

    rewrite(&fixture.notes.join("kettle.md"), "# Kettle\n\nDescale it with vinegar instead.\n");
    library.update().unwrap();
    library.update_vectors(&mut model, &quiet()).unwrap();
    assert!(!index.is_current(), "a kept index learns that it is out of date");
}

/// Moving a file changes no passage, and so nothing for the model to read -
/// but it changes where every chunk is, and the index must say the new
/// place.
#[test]
fn an_index_follows_a_moved_chunk_without_reading_it_again() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    std::fs::create_dir_all(fixture.notes.join("bikes")).unwrap();
    std::fs::rename(fixture.notes.join("bicycle.md"), fixture.notes.join("bikes").join("bicycle.md")).unwrap();
    library.update().unwrap();
    let report = library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(report.embedded, 0);
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let query = model.embed(&["chain oil rainy ride"], Role::Query).unwrap().pop().unwrap();
    let hit = &index.search(&query, 1).unwrap()[0];
    assert_eq!(hit.path, fixture.notes.join("bikes").join("bicycle.md"));
    assert_eq!(index.behind(), 0);
}

#[test]
fn the_closest_document_comes_first_once_per_document() {
    let fixture = Fixture::new(&[
        ("kettle.md", "# Kettle\n\nDescale the kettle.\n\n## Again\n\nDescale the kettle with acid.\n"),
        ("bicycle.md", "# Bicycle\n\nOil the chain.\n"),
    ]);
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();

    let query = model.embed(&["descale kettle"], Role::Query).unwrap().pop().unwrap();
    let hits = index.search(&query, 10).unwrap();
    assert_eq!(hits.len(), 2, "two chunks of the kettle note are one result");
    assert!(hits[0].path.ends_with("kettle.md"));
    assert!(hits[0].score > hits[1].score);
    assert!(hits[0].score <= 1.0 + 1e-5, "a cosine of unit vectors");
}

/// Each model keeps its own store, so two can be measured over the same
/// library; removing one leaves the other as it was.
#[test]
fn two_models_keep_their_vectors_side_by_side() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut first = Hashing::new("first");
    let mut second = Hashing::new("second");
    library.update_vectors(&mut first, &quiet()).unwrap();
    library.update_vectors(&mut second, &quiet()).unwrap();
    assert!(fixture.store.join("vectors/first/vectors.bin").exists());
    assert!(fixture.store.join("vectors/second/vectors.bin").exists());

    assert!(library.remove_vectors("first").unwrap());
    assert!(library.semantic(&Hashing::new("second")).unwrap().is_some());
    assert!(library.semantic(&Hashing::new("first")).unwrap().is_none());
    assert!(!library.remove_vectors("first").unwrap());
}

/// Computing vectors is the expensive step, and it is written down as it
/// goes: an update that fails half way keeps the half it paid for.
#[test]
fn an_update_that_fails_keeps_what_it_computed() {
    let many: Vec<(String, String)> = (0..100)
        .map(|i| (format!("note-{i:03}.md"), format!("# Note {i}\n\nThis is note number {i}.\n")))
        .collect();
    let borrowed: Vec<(&str, &str)> = many.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
    let fixture = Fixture::new(&borrowed);
    let library = fixture.library();

    let mut failing = Hashing::new("hash");
    failing.fail_on_call = Some(2);
    assert!(library.update_vectors(&mut failing, &quiet()).is_err());
    let kept = failing.read.get();
    assert!(kept > 0 && kept < 100, "the first batch was read: {kept}");

    // What it computed is searchable already, and the index says how much
    // it does not cover.
    let partial = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    assert_eq!(partial.len(), kept);
    assert_eq!(partial.behind(), 100 - kept);

    let mut model = Hashing::new("hash");
    let resumed = library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(resumed.embedded, 100 - kept, "only the rest is read");
    let whole = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    assert_eq!((whole.len(), whole.behind()), (100, 0));
}

/// The index is derived from the store and can be thrown away: the next
/// update builds it again from the vectors already computed, reading
/// nothing with the model.
#[test]
fn a_lost_or_damaged_index_is_built_again_from_the_store() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index_file = fixture.store.join("vectors").join("hash").join("index.bin");

    std::fs::write(&index_file, b"not an index").unwrap();
    assert!(library.semantic(&Hashing::new("hash")).unwrap().is_none(), "a damaged index is not searched");
    let report = library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(report.embedded, 0);
    assert_eq!(library.semantic(&Hashing::new("hash")).unwrap().unwrap().len(), 4);

    std::fs::remove_file(&index_file).unwrap();
    library.update_vectors(&mut model, &quiet()).unwrap();
    assert_eq!(model.read.get(), 4, "the model read every passage once, in the first update");
    assert_eq!(library.semantic(&Hashing::new("hash")).unwrap().unwrap().len(), 4);
}

/// Hits read from the full-text index: the chunk's own title and text, the
/// score the cosine, the example's own file left out.
#[test]
fn hits_by_meaning_carry_the_chunk_and_can_leave_one_file_out() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let finder = library.finder().unwrap().unwrap();

    let vector = model.embed(&["Descale the kettle with citric acid"], Role::Passage).unwrap().pop().unwrap();
    let hits = index.hits(&finder, &vector, 2, &|_| true).unwrap();
    assert_eq!(hits[0].title, "Kettle");
    assert!(hits[0].fragment.contains("citric acid"));
    assert!(hits[0].highlights.is_empty());
    assert!(hits[0].score > 0.5 && hits[0].score <= 1.0 + 1e-5);

    let kettle = hits[0].path.clone();
    let others = index.hits(&finder, &vector, 2, &|path| path != kettle).unwrap();
    assert_eq!(others.len(), 2, "the limit still holds without the left-out file");
    assert!(others.iter().all(|hit| hit.path != kettle));
}

/// What narrows a search narrows the meaning too: a document that is not
/// asked for is not found however close it is, and the nearest of the rest
/// are.
#[test]
fn the_meaning_is_narrowed_as_the_words_are() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let finder = library.finder().unwrap().unwrap();
    let mut ask = |typed: &str| {
        let question = nooma_core::Question::read(typed);
        let vector = model.embed(&[&question.words()], Role::Query).unwrap().pop().unwrap();
        nooma_core::hybrid::search(&finder, Some((&index, &vector)), &question, 10).unwrap().hits
    };
    let all = ask("descale the kettle with citric acid");
    assert_eq!(all[0].hit.title, "Kettle");
    assert!(all[0].meaning.is_some());
    let name = all[0].hit.path.file_stem().unwrap().to_string_lossy().into_owned();
    for narrowed in [
        format!("descale the kettle with citric acid -path:{name}"),
        "descale the kettle with citric acid -citric".to_string(),
    ] {
        let rest = ask(&narrowed);
        assert_eq!(rest.len(), all.len() - 1, "{narrowed}");
        assert!(rest.iter().all(|row| row.hit.title != "Kettle"), "{narrowed}");
        assert!(rest.iter().any(|row| row.meaning.is_some()), "{narrowed}");
    }
    assert!(ask("descale the kettle type:pdf").is_empty());
}

/// `like:` puts the documents in order by how near they are to one of the
/// library, all of it and not its beginning, with no model at hand.
#[test]
fn a_document_leads_to_the_ones_that_say_the_same() {
    let filler = "Nothing of note happened on this page of the diary. ".repeat(60);
    let diary = format!("# Diary\n\n{filler}\n\n## May\n\nDescaled the kettle with citric acid. See [[bicycle]].\n");
    let mut notes = notes();
    notes.push(("diary.md", &diary));
    notes.push(("old/kettle.txt", "The kettle was bought in a shop on the corner.\n"));
    let fixture = Fixture::new(&notes);
    // Of two of one name, the one changed last is meant.
    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    let old = std::fs::File::options().write(true).open(fixture.notes.join("old/kettle.txt")).unwrap();
    old.set_modified(long_ago).unwrap();
    let library = fixture.library();
    library.update_vectors(&mut Hashing::new("hash"), &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let finder = library.finder().unwrap().unwrap();
    let ask = |typed: &str| nooma_core::hybrid::search(&finder, Some((&index, &[])), &nooma_core::Question::read(typed), 10).unwrap();
    let names = |typed: &str| -> Vec<String> {
        let hits = ask(typed).hits;
        hits.iter()
            .map(|row| row.hit.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };

    let answer = ask("like:kettle.md");
    assert_eq!(answer.examples, [fixture.notes.join("kettle.md")]);
    assert_eq!(answer.hits.len(), 5, "all but the document itself");
    assert!(answer.all_words, "no word was asked for that a row does not hold");
    assert_eq!(names("like:kettle.md"), names("like:Kettle"), "the extension may be left out, and the case");
    assert_eq!(ask("like:old/kettle").examples, [fixture.notes.join("old/kettle.txt")]);

    // The words beside it must be held; the operators narrow as ever.
    assert_eq!(names("like:kettle.md citric"), ["diary.md"]);
    assert_eq!(names("like:kettle.md type:txt"), ["kettle.txt"]);
    assert!(!names("like:kettle.md -citric").contains(&"diary.md".to_string()));

    // A link either way is said, and only a link.
    let linked = |typed: &str| -> Vec<String> {
        let hits = ask(typed).hits;
        let linked = hits.iter().filter(|row| row.linked);
        linked.map(|row| row.hit.title.clone()).collect()
    };
    assert_eq!(linked("like:diary.md"), ["Bicycle"]);
    assert_eq!(linked("like:bicycle.md"), ["Diary"]);
    assert!(linked("like:kettle.md").is_empty());

    // Between two of them, and of one that is not there.
    assert_eq!(ask("like:kettle.md like:bicycle.md").hits.len(), 4);
    let nobody = ask("like:nobody.md");
    assert!(nobody.examples.is_empty() && nobody.hits.is_empty());
    let without = nooma_core::hybrid::words(&finder, &nooma_core::Question::read("like:kettle.md"), 10).unwrap();
    assert!(without.hits.is_empty() && without.examples.len() == 1, "no vectors, no likeness");
}

fn query(text: &str, expect: &str, group: &str) -> EvalQuery {
    EvalQuery {
        query: text.to_string(),
        expect: vec![expect.to_string()],
        group: Some(group.to_string()),
    }
}

#[test]
fn an_evaluation_counts_where_each_answer_landed() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let set = QuerySet {
        queries: vec![
            query("descale kettle", "kettle.md", "en"),
            query("tomatoes water", "garden/tomatoes.md", "en"),
            query("зелёный чай", "чай.md", "ru"),
            query("something nobody wrote", "bicycle.md", "en"),
        ],
    };
    let evaluation = Evaluation::new(&library, set).unwrap();

    let fulltext = evaluation.fulltext().unwrap();
    assert_eq!(fulltext.overall.queries, 4);
    assert_eq!(fulltext.outcomes[0].rank, Some(1));
    assert_eq!(
        fulltext.outcomes[1].top.first().map(String::as_str),
        Some("garden/tomatoes.md"),
        "named inside the source, with /"
    );
    assert_eq!(fulltext.outcomes[3].rank, None);
    assert!((fulltext.overall.hit_at_1 - 0.75).abs() < 1e-9);
    assert_eq!(fulltext.groups["ru"].queries, 1);
    assert_eq!(fulltext.groups["en"].queries, 3);

    let mut model = Hashing::new("hash");
    assert!(matches!(evaluation.semantic(&mut model), Err(Error::VectorsBehind { documents: 4, .. })));
    library.update_vectors(&mut model, &quiet()).unwrap();
    let semantic = evaluation.semantic(&mut model).unwrap();
    assert_eq!(semantic.engine, "hash");
    assert_eq!(semantic.outcomes[0].rank, Some(1));

    let hybrid = evaluation.hybrid(&mut model).unwrap();
    assert_eq!(hybrid.engine, "hash hybrid");
    assert_eq!(hybrid.outcomes[0].rank, Some(1));
    assert_eq!(hybrid.overall.queries, 4);
}

/// `find` asks both halves and shows one list: a document found by the words
/// and by the meaning is one row, and says where each put it.
#[test]
fn a_search_ranks_both_halves_as_one_list() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let finder = library.finder().unwrap().unwrap();

    let vector = model.embed(&["descale kettle"], Role::Query).unwrap().pop().unwrap();
    let answer = nooma_core::hybrid::search(&finder, Some((&index, &vector)), &nooma_core::Question::read("descale kettle"), 10).unwrap();
    assert!(answer.all_words);
    assert_eq!(answer.hits[0].hit.title, "Kettle");
    assert_eq!(answer.hits[0].words.map(|place| place.rank), Some(1));
    assert_eq!(answer.hits[0].meaning.map(|place| place.rank), Some(1));
    assert_eq!(answer.hits[0].words.and_then(|place| place.share), Some(1.0));
    let mut paths: Vec<_> = answer.hits.iter().map(|ranked| ranked.hit.path.clone()).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), answer.hits.len(), "one row per document");

    let alone = nooma_core::hybrid::search(&finder, None, &nooma_core::Question::read("descale kettle"), 10).unwrap();
    assert_eq!(alone.hits.len(), 1, "without vectors, the words answer alone");
    assert!(alone.hits[0].meaning.is_none());
}

/// A misspelt path in a query set would count as a miss for every engine,
/// and read as all of them being worse than they are.
#[test]
fn a_query_set_naming_a_document_the_library_lacks_is_refused() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let set = QuerySet {
        queries: vec![query("kettle", "kettel.md", "en")],
    };
    let error = Evaluation::new(&library, set).unwrap_err();
    assert!(error.to_string().contains("kettel.md"), "{error}");
}

/// A hit by meaning points at the chunk that matched, not the top of its
/// file: its line, its headings, its own opening for a fragment.
#[test]
fn a_hit_by_meaning_is_the_chunk_that_matched() {
    let fixture = Fixture::new(&[(
        "kitchen.md",
        "# Kitchen\n\n## Espresso\n\nDial the grinder in at eighteen grams.\n\n## Kettle\n\nDescale the kettle with citric acid.\n",
    )]);
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let finder = library.finder().unwrap().unwrap();

    let vector = model.embed(&["descale kettle citric acid"], Role::Query).unwrap().pop().unwrap();
    let hits = index.hits(&finder, &vector, 1, &|_| true).unwrap();
    assert_eq!(hits[0].headings, vec!["Kitchen".to_string(), "Kettle".to_string()]);
    assert_eq!(hits[0].line, 9, "the line its text starts on");
    assert!(hits[0].fragment.starts_with("Descale"), "{}", hits[0].fragment);
}

/// Words hashed into 63 buckets, and a 64th that says only whether a text is
/// written in Cyrillic, heavier than a word or two: a stand-in for a model
/// whose vectors carry their language - and, given the axis, one whose
/// language was measured.
struct Accented {
    id: &'static str,
    language: Option<LanguageAxes>,
}

impl Accented {
    fn plain(id: &'static str) -> Self {
        Self { id, language: None }
    }

    fn measured(id: &'static str) -> Self {
        let mut axis = vec![0.0f32; 64];
        axis[63] = 1.0;
        Self {
            id,
            language: Some(LanguageAxes {
                sets: vec!["stand-in".to_string()],
                recipe: id.to_string(),
                axes: vec![axis],
            }),
        }
    }
}

impl Model for Accented {
    fn model_id(&self) -> &str {
        self.id
    }

    fn dimensions(&self) -> usize {
        64
    }

    fn language(&self) -> Option<&LanguageAxes> {
        self.language.as_ref()
    }
}

impl Embedder for Accented {
    fn embed(&mut self, texts: &[&str], _role: Role) -> nooma_core::Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .map(|text| {
                let mut vector = vec![0.0f32; 64];
                for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
                    let bucket = blake3::hash(word.to_lowercase().as_bytes()).as_bytes()[0] as usize % 63;
                    vector[bucket] += 1.0;
                }
                if text.chars().any(|c| matches!(c, '\u{0400}'..='\u{04FF}')) {
                    vector[63] = 3.0;
                }
                nooma_core::embed::normalize(&mut vector);
                vector
            })
            .collect())
    }
}

/// A question in Russian about the kettle note, which is in English. Compared
/// as the stand-in makes them, the vectors put the one Russian note first -
/// for its alphabet; compared without the language, the kettle note leads.
#[test]
fn the_language_of_a_text_is_not_what_is_compared() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    let question = "как descale kettle";
    let first = |model: &mut Accented| {
        library.update_vectors(model, &quiet()).unwrap();
        let index = library.semantic(model).unwrap().unwrap();
        let vector = model.embed(&[question], Role::Query).unwrap().pop().unwrap();
        index.search(&vector, 4).unwrap()[0].path.clone()
    };
    assert!(first(&mut Accented::plain("plain")).ends_with("чай.md"), "the stand-in must carry its language");
    assert!(first(&mut Accented::measured("measured")).ends_with("kettle.md"));

    // Closeness outside the graph is measured the same way.
    let mut model = Accented::measured("measured");
    let index = library.semantic(&model).unwrap().unwrap();
    let vectors = model.embed(&[question, "Descale the kettle.", "Зелёный чай."], Role::Passage).unwrap();
    let close = index.closeness(&vectors[0], &vectors[1..]);
    assert!(close[0] > close[1], "{close:?}");
}

/// The graph holds vectors in the space they are compared in. A model whose
/// language comes to be measured searches nothing until the index is built
/// again - from the store, without reading a passage.
#[test]
fn an_index_built_in_another_space_is_built_again_from_the_store() {
    let fixture = Fixture::new(&notes());
    let library = fixture.library();
    library.update_vectors(&mut Accented::plain("accented"), &quiet()).unwrap();
    let measured = Accented::measured("accented");
    assert!(library.semantic(&Accented::plain("accented")).unwrap().is_some());
    assert!(library.semantic(&measured).unwrap().is_none(), "an index of another space is not searched");

    let mut measured = measured;
    let report = library.update_vectors(&mut measured, &quiet()).unwrap();
    assert_eq!(report.embedded, 0, "the vectors are kept: only the graph is built again");
    let index = library.semantic(&measured).unwrap().expect("built in the measured space");
    assert_eq!(index.behind(), 0);
    assert!(library.semantic(&Accented::plain("accented")).unwrap().is_none());

    // Built again, it answers as an index built in that space from the start.
    let fresh = Fixture::new(&notes());
    let fresh_library = fresh.library();
    let mut from_start = Accented::measured("accented");
    fresh_library.update_vectors(&mut from_start, &quiet()).unwrap();
    let fresh_index = fresh_library.semantic(&from_start).unwrap().unwrap();
    let vector = measured.embed(&["зелёный чай, сколько градусов"], Role::Query).unwrap().pop().unwrap();
    let scores = |index: &nooma_core::SemanticIndex| index.search(&vector, 4).unwrap().iter().map(|hit| hit.score).collect::<Vec<_>>();
    let (rebuilt, built) = (scores(&index), scores(&fresh_index));
    assert_eq!(rebuilt.len(), built.len());
    for (a, b) in rebuilt.iter().zip(&built) {
        assert!((a - b).abs() < 1e-5, "{rebuilt:?} against {built:?}");
    }
}

/// A row the meaning found shows the sentence that answered the question,
/// not the top of its chunk, and says where it is.
#[test]
fn a_hit_by_meaning_shows_the_sentence_closest_to_the_question() {
    let fixture = Fixture::new(&[(
        "kitchen.md",
        "# Kitchen\n\nThe espresso grinder sits on the left. Wipe the drip tray on Fridays. Descale the kettle with citric acid.\n",
    )]);
    let library = fixture.library();
    let mut model = Hashing::new("hash");
    library.update_vectors(&mut model, &quiet()).unwrap();
    let index = library.semantic(&Hashing::new("hash")).unwrap().unwrap();
    let finder = library.finder().unwrap().unwrap();

    let vector = model.embed(&["descale kettle citric"], Role::Query).unwrap().pop().unwrap();
    let mut hit = index.hits(&finder, &vector, 1, &|_| true).unwrap().remove(0);
    assert!(hit.fragment.starts_with("The espresso"), "{}", hit.fragment);
    assert!(nooma_core::why::explain(&finder, &index, &mut model, &vector, &mut hit).unwrap());
    let closest = hit.closest.clone().expect("the sentence is marked");
    assert_eq!(&hit.fragment[closest], "Descale the kettle with citric acid.");
    assert!(hit.fragment.starts_with('…'), "text before it was left out: {}", hit.fragment);
    assert!(hit.highlights.is_empty(), "no word is claimed to match");
}
