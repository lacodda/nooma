//! The document library end to end: folders in, search results out.
//!
//! Every test works on a copy of the synthetic corpus in `tests/corpus`, so a
//! test that edits or deletes a file cannot disturb another. None of the text
//! is real: the corpus is written for these tests, in English and in Russian,
//! because a search that only works in one of them is not the product.

use std::path::{Path, PathBuf};

use nooma_core::{Error, Library};

struct Fixture {
    _dir: tempfile::TempDir,
    corpus: PathBuf,
    store: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let corpus = dir.path().join("corpus");
        copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus"), &corpus);
        let store = dir.path().join("store");
        Self { _dir: dir, corpus, store }
    }

    fn library(&self) -> Library {
        Library::open_at(&self.store).unwrap()
    }

    /// A library with the whole corpus as its one source, indexed.
    fn indexed(&self) -> Library {
        let mut library = self.library();
        library.add_source(&self.corpus, Vec::new()).unwrap();
        library.update().unwrap();
        library
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.corpus.join(rel)
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn found(library: &Library, query: &str) -> Vec<String> {
    library
        .search(query, 10)
        .unwrap()
        .hits
        .into_iter()
        .map(|found| found.hit.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

/// Rewrite a file so its size or time changes for certain: the manifest
/// skips a file whose size and modification time both match.
fn rewrite(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(later).unwrap();
}

#[test]
fn the_first_update_reads_every_document() {
    let fixture = Fixture::new();
    let mut library = fixture.library();
    library.add_source(&fixture.corpus, Vec::new()).unwrap();
    let report = library.update().unwrap();
    assert_eq!(report.documents, 9);
    assert_eq!(report.indexed, 9);
    assert_eq!(report.rebuilt, None, "a first run is not a rebuild");
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
}

#[test]
fn a_russian_word_finds_its_other_forms() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    // The note says "Договор", "Договоры" and "Гарантийные"; none of these
    // query forms occurs in it letter for letter.
    assert_eq!(found(&library, "договоров").first().map(String::as_str), Some("договоры.md"));
    assert!(found(&library, "гарантии").contains(&"договоры.md".to_string()));
}

#[test]
fn an_english_word_finds_its_other_forms() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    assert_eq!(found(&library, "warranties claimed").first().map(String::as_str), Some("receipts.md"));
}

#[test]
fn yo_is_found_by_ye() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    assert_eq!(found(&library, "елочные"), vec!["встреча.md"]);
}

#[test]
fn a_code_is_found_whole() {
    let fixture = Fixture::new();
    // The parts of the code, apart and out of order: a code is a sequence.
    std::fs::write(
        fixture.path("home/plans.txt"),
        "Plans for 0114 and 2025, inv.
",
    )
    .unwrap();
    let library = fixture.indexed();
    assert_eq!(found(&library, "INV-2025-0114"), vec!["receipts.md"]);
    assert_eq!(found(&library, "E4012"), vec!["release-notes.md"]);
}

#[test]
fn every_word_must_match_while_some_document_has_them_all() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    // "greenhouse" is in two documents, "vents" in one: both words together
    // name only the garden file.
    assert_eq!(found(&library, "greenhouse vents"), vec!["garden.txt"]);
}

#[test]
fn when_no_document_has_every_word_any_word_will_do() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let hits = found(&library, "greenhouse zeppelin");
    assert!(hits.contains(&"garden.txt".to_string()), "{hits:?}");
}

#[test]
fn a_hit_is_one_document_at_its_best_chunk() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let hits = library.search("steam wand leaking", 10).unwrap().hits;
    assert_eq!(hits.len(), 1);
    let hit = &hits[0].hit;
    assert_eq!(hit.title, "Kitchen appliances");
    assert_eq!(hit.headings, vec!["Kitchen appliances", "Espresso setup"]);
    assert_eq!(hit.line, 9, "the chunk starts at its first paragraph, under the heading");
    assert_eq!(hit.kind, "markdown");
    assert!(hit.tags.contains(&"appliances".to_string()));
    // The highlights point at the matching words inside the fragment.
    let marked: Vec<&str> = hit.highlights.iter().map(|r| &hit.fragment[r.clone()]).collect();
    assert!(marked.iter().any(|w| w.eq_ignore_ascii_case("steam")), "{marked:?} in {:?}", hit.fragment);
}

#[test]
fn a_heading_inside_a_code_fence_is_not_a_heading() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let hits = library.search("retry", 10).unwrap().hits;
    assert_eq!(hits[0].hit.headings, vec!["Release notes draft"]);
}

#[test]
fn a_tag_finds_its_note() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    assert_eq!(found(&library, "housing"), vec!["moving-checklist.md"]);
    assert_eq!(found(&library, "юридическое"), vec!["договоры.md"]);
}

/// A note is found by the title of a note that links to it — the vault's
/// own sense of what it is about.
#[test]
fn a_note_is_found_by_what_links_to_it() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    // "Appliance receipts" links to the checklist; the checklist itself never
    // says "receipts".
    let hits = found(&library, "receipts");
    assert!(hits.contains(&"moving-checklist.md".to_string()), "{hits:?}");
    assert_eq!(hits.first().map(String::as_str), Some("receipts.md"), "the note's own words still win");
}

#[test]
fn nothing_changed_means_nothing_read() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let report = library.update().unwrap();
    assert_eq!((report.indexed, report.removed, report.documents), (0, 0, 9));
}

#[test]
fn an_edited_file_is_read_again_and_found_by_its_new_words() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    rewrite(&fixture.path("home/garden.txt"), "Plant the zucchini in May.\n");
    let report = library.update().unwrap();
    assert_eq!(report.indexed, 1);
    assert_eq!(found(&library, "zucchini"), vec!["garden.txt"]);
    assert!(found(&library, "vents").is_empty(), "the old words must be gone");
}

#[test]
fn a_touched_file_with_the_same_bytes_is_not_reindexed() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let path = fixture.path("home/garden.txt");
    let text = std::fs::read_to_string(&path).unwrap();
    rewrite(&path, &text);
    assert_eq!(library.update().unwrap().indexed, 0);
}

#[test]
fn a_deleted_file_leaves_the_index() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    std::fs::remove_file(fixture.path("home/garden.txt")).unwrap();
    let report = library.update().unwrap();
    assert_eq!((report.removed, report.documents), (1, 8));
    assert!(found(&library, "vents").is_empty());
}

#[test]
fn a_new_link_reindexes_its_target() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    assert!(found(&library, "sunday").contains(&"2025-03-02.md".to_string()));
    assert!(!found(&library, "sunday").contains(&"garden.txt".to_string()));
    // A journal entry starts linking the release notes: they are now found
    // by the entry's title, without having changed themselves.
    rewrite(&fixture.path("journal/2025-03-02.md"), "# Sunday\n\nReread [[release-notes]].\n");
    let report = library.update().unwrap();
    assert_eq!(report.indexed, 2, "the edited note and the note it now links to");
    assert!(found(&library, "sunday").contains(&"release-notes.md".to_string()));
}

#[test]
fn a_removed_source_leaves_the_index_at_the_next_update() {
    let fixture = Fixture::new();
    let mut library = fixture.indexed();
    library.remove_source(&fixture.corpus).unwrap();
    let report = library.update().unwrap();
    assert_eq!((report.removed, report.documents), (9, 0));
    assert!(found(&library, "greenhouse").is_empty());
}

#[test]
fn an_unreachable_source_keeps_its_documents() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let moved = fixture.corpus.with_file_name("unplugged");
    std::fs::rename(&fixture.corpus, &moved).unwrap();
    let report = library.update().unwrap();
    assert_eq!(report.unavailable, vec![fixture.corpus.clone()]);
    assert_eq!((report.removed, report.documents), (0, 9));
    assert_eq!(found(&library, "vents"), vec!["garden.txt"]);
}

#[test]
fn exclusions_hidden_folders_and_ignore_files_are_honoured() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.path(".obsidian")).unwrap();
    std::fs::write(fixture.path(".obsidian/workspace.md"), "hiddenword\n").unwrap();
    std::fs::write(fixture.path("journal/.nooma-ignore"), "2025-03-09.md\n").unwrap();
    let mut library = fixture.library();
    library.add_source(&fixture.corpus, vec!["work/".to_string()]).unwrap();
    let report = library.update().unwrap();
    assert_eq!(report.documents, 5, "9 less three in work/ less one ignored");
    assert!(found(&library, "hiddenword").is_empty());
    assert!(found(&library, "договоров").is_empty());
    assert!(found(&library, "набережной").is_empty());
}

#[test]
fn text_in_a_legacy_encoding_is_read_and_the_guess_is_reported() {
    let fixture = Fixture::new();
    let legacy: Vec<u8> = "Сторож обходит склад дважды за ночь и записывает показания счётчиков в журнал."
        .chars()
        .map(|c| match c {
            // Windows-1251: А..я at 0xC0..0xFF, ё at 0xB8.
            'А'..='я' => (c as u32 - 'А' as u32 + 0xC0) as u8,
            'ё' => 0xB8,
            c => c as u8,
        })
        .collect();
    std::fs::write(fixture.path("home/legacy.txt"), legacy).unwrap();
    std::fs::write(fixture.path("home/blob.txt"), [0u8, 1, 2, 3, 0xFF, 0xFE, 7, 8].repeat(64)).unwrap();
    let mut library = fixture.library();
    library.add_source(&fixture.corpus, Vec::new()).unwrap();
    let report = library.update().unwrap();
    assert_eq!(report.guessed.len(), 1);
    assert!(report.guessed[0].path.ends_with("legacy.txt"));
    assert_eq!(report.guessed[0].encoding, "windows-1251");
    assert_eq!(report.skipped.len(), 1, "{:?}", report.skipped);
    assert!(report.skipped[0].path.ends_with("blob.txt"));
    assert_eq!(report.skipped[0].reason, "binary data, not text");
    assert_eq!(report.documents, 10);
    assert_eq!(found(&library, "сторож журнал"), vec!["legacy.txt"]);
    assert!(library.update().unwrap().guessed.is_empty(), "a file read before is not guessed for again");
}

#[test]
fn overlapping_sources_are_refused() {
    let fixture = Fixture::new();
    let mut library = fixture.library();
    library.add_source(&fixture.path("home"), Vec::new()).unwrap();
    assert!(matches!(library.add_source(&fixture.corpus, Vec::new()), Err(Error::SourceOverlap { .. })));
    assert!(matches!(
        library.add_source(&fixture.path("home"), Vec::new()),
        Err(Error::SourceOverlap { .. })
    ));
    library.add_source(&fixture.path("work"), Vec::new()).unwrap();
    assert_eq!(fixture.library().sources().len(), 2, "sources persist");
}

#[test]
fn a_library_of_another_format_is_refused_then_rebuilt() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let manifest = fixture.store.join("manifest.json");
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    json["chunker_version"] = serde_json::json!(0);
    std::fs::write(&manifest, serde_json::to_vec(&json).unwrap()).unwrap();

    let error = library.search("greenhouse", 10).unwrap_err();
    assert!(error.is_stale_index(), "{error}");
    assert!(library.status().unwrap().stale.is_some());

    let report = library.update().unwrap();
    assert!(report.rebuilt.is_some());
    assert_eq!(report.indexed, 9);
    assert!(!found(&library, "greenhouse").is_empty());
}

#[test]
fn a_second_writer_is_told_the_library_is_busy() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let index = tantivy::Index::open_in_dir(fixture.store.join(format!("fulltext-{}", nooma_core::library::FULLTEXT_FORMAT_VERSION))).unwrap();
    let _held: tantivy::IndexWriter = index.writer(15_000_000).unwrap();
    assert!(matches!(library.update(), Err(Error::Busy)));
    // Reading is not writing: the stored index still answers.
    assert_eq!(found(&library, "vents"), vec!["garden.txt"]);
}

#[test]
fn an_empty_query_or_library_finds_nothing_without_failing() {
    let fixture = Fixture::new();
    assert!(fixture.library().search("anything", 10).unwrap().hits.is_empty());
    let library = fixture.indexed();
    assert!(library.search("   ", 10).unwrap().hits.is_empty());
    assert!(library.search("greenhouse", 0).unwrap().hits.is_empty());
    // Syntax a person types by accident is not an error.
    assert!(library.search("\"unclosed (", 10).is_ok());
}

/// The target's backlinks field holds the linking note's title, so renaming
/// the linking note has to reach a target whose own bytes never changed.
#[test]
fn a_linking_note_renamed_reaches_its_targets() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    rewrite(&fixture.path("home/receipts.md"), "# Purchase papers\n\nSee [[moving-checklist]].\n");
    library.update().unwrap();
    let hits = found(&library, "papers");
    assert!(hits.contains(&"moving-checklist.md".to_string()), "{hits:?}");
    assert!(!found(&library, "appliance receipts").contains(&"moving-checklist.md".to_string()));
}

/// A second note with the same name makes a bare link ambiguous, and an
/// ambiguous link points nowhere: the first note loses the backlink although
/// neither it nor the linking note changed.
#[test]
fn a_new_namesake_takes_a_backlink_away() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    assert!(found(&library, "receipts").contains(&"moving-checklist.md".to_string()));
    std::fs::write(fixture.path("work/moving-checklist.md"), "# Office move\n").unwrap();
    library.update().unwrap();
    let hits = library.search("receipts", 10).unwrap().hits;
    assert!(!hits.iter().any(|found| found.hit.path.ends_with("home/moving-checklist.md")), "{hits:?}");
}

/// A finder is kept open between searches; an update, by this library object
/// or another, has to reach it without reopening.
#[test]
fn a_kept_finder_sees_later_updates() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let finder = library.finder().unwrap().expect("indexed");
    assert!(finder.search(&nooma_core::Question::read("zucchini"), 10).unwrap().hits.is_empty());
    rewrite(
        &fixture.path("home/garden.txt"),
        "Plant the zucchini in May.
",
    );
    fixture.library().update().unwrap();
    assert_eq!(finder.search(&nooma_core::Question::read("zucchini"), 10).unwrap().hits.len(), 1);
}

/// Starting over - a new chunker, say - must work while a window holds the
/// index open: on Windows, deleting the files it has mapped is refused.
#[test]
fn starting_over_works_while_a_finder_holds_the_index() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let finder = library.finder().unwrap().expect("indexed");
    let manifest = fixture.store.join("manifest.json");
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    json["chunker_version"] = serde_json::json!(0);
    std::fs::write(&manifest, serde_json::to_vec(&json).unwrap()).unwrap();
    // Gone in the same breath: a stale manifest cannot say it was ever there,
    // so only emptying the index as a whole takes its chunks out.
    std::fs::remove_file(fixture.path("home/garden.txt")).unwrap();

    let report = library.update().unwrap();
    assert!(report.rebuilt.is_some());
    assert_eq!(report.documents, 8);
    assert!(finder.search(&nooma_core::Question::read("vents"), 10).unwrap().hits.is_empty());
    let index = tantivy::Index::open_in_dir(fixture.store.join(format!("fulltext-{}", nooma_core::library::FULLTEXT_FORMAT_VERSION))).unwrap();
    let held = index.reader().unwrap().searcher().num_docs() as usize;
    assert_eq!(held, library.status().unwrap().chunks, "the rebuilt index holds each chunk once");
}

#[test]
fn a_missing_index_with_a_manifest_is_rebuilt_not_trusted() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    std::fs::remove_dir_all(fixture.store.join(format!("fulltext-{}", nooma_core::library::FULLTEXT_FORMAT_VERSION))).unwrap();
    let report = library.update().unwrap();
    assert!(report.rebuilt.is_some());
    assert_eq!(report.indexed, 9, "a manifest without its index describes nothing");
    assert_eq!(found(&library, "vents"), vec!["garden.txt"]);
}

/// A library over a few notes written here, for what the shared corpus is
/// too small or too varied to show.
fn library_of(notes: &[(&str, &str)]) -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("notes");
    std::fs::create_dir_all(&root).unwrap();
    for (name, text) in notes {
        std::fs::write(root.join(name), text).unwrap();
    }
    let mut library = Library::open_at(dir.path().join("store")).unwrap();
    library.add_source(&root, Vec::new()).unwrap();
    library.update().unwrap();
    (dir, library)
}

/// When no document holds every word, the answer is the documents holding
/// some - and it says so, with how much of the question each one holds.
#[test]
fn an_answer_says_whether_its_hits_hold_every_word() {
    let fixture = Fixture::new();
    let library = fixture.indexed();
    let all = library.search("greenhouse vents", 10).unwrap();
    assert!(all.all_words);
    assert_eq!(all.hits[0].share, 1.0);

    let some = library.search("greenhouse zeppelin", 10).unwrap();
    assert!(!some.all_words);
    let garden = some.hits.iter().find(|found| found.hit.path.ends_with("garden.txt")).unwrap();
    assert_eq!(garden.share, 0.5, "one word of two");
}

/// A word every note holds matches every note: a question with one word
/// nobody wrote came back as the notes that share its "the". Such a word is
/// left out when the words are taken one by one.
#[test]
fn a_name_is_found_among_words_the_answer_does_not_use() {
    // The decoys hold every piece of the name, in their titles too, and more
    // of the question's other words than the answer does.
    let (_dir, library) = library_of(&[
        (
            "batch",
            "# Batch days\n\nThe app sends at most seven days in one batch; the limit is there for a slow line.\n",
        ),
        ("max.md", "# The app's max\n\nWhat the limit of days is, and where a batch is set.\n"),
        ("settings.md", "# Settings\n\nRead at the start: `APP_MAX_BATCH_DAYS`, `APP_COLOUR`.\n"),
        ("other.md", "# Colours\n\nPaint and paper.\n"),
    ]);
    let answer = library.search("what limit of days does APP_MAX_BATCH_DAYS set in a batch", 10).unwrap();
    assert!(!answer.all_words);
    assert_eq!(answer.hits[0].hit.title, "Settings", "{:?}", answer.hits);
    assert!(answer.hits[0].share > 0.9, "holding the name is holding the question: {}", answer.hits[0].share);
    assert!(answer.hits[1..].iter().all(|hit| hit.share < 0.9), "{:?}", answer.hits);
}

#[test]
fn a_code_is_found_by_its_beginning() {
    let (_dir, library) = library_of(&[
        ("log.md", "# Log\n\nThe crash came with 2c724f8b91d0 and went with the next one.\n"),
        ("key.md", "# Keys\n\nThe old one is 63:18:39:a0:5d:5e:00:11.\n"),
        ("other.md", "# Colours\n\nPaint and paper.\n"),
    ]);
    assert_eq!(found(&library, "what broke in 2c724f8"), ["log.md"]);
    assert_eq!(found(&library, "whose key is 63:18:39:A0:5D"), ["key.md"]);
}

#[test]
fn a_colon_or_an_apostrophe_is_not_an_order() {
    let (_dir, library) = library_of(&[
        ("path.md", "# Paths\n\nIt is `std::path::Path` that holds them, and it doesn't own a thing.\n"),
        ("error.md", "# A dead printer\n\nError: no such device. Turn it off and on.\n"),
        ("other.md", "# Colours\n\nPaint and paper.\n"),
    ]);
    assert_eq!(found(&library, "std::path::Path"), ["path.md"]);
    assert_eq!(found(&library, "Error: no such device"), ["error.md"]);
    assert_eq!(found(&library, "doesn't own"), ["path.md"]);
    assert_eq!(found(&library, "Ошибка: printer"), ["error.md"]);
}

#[test]
fn a_phrase_is_kept_and_a_refused_word_keeps_a_document_out() {
    let (_dir, library) = library_of(&[
        ("a.md", "# First\n\nThe steam wand leaks at the joint.\n"),
        ("b.md", "# Second\n\nThe wand of a steam iron is called something else; it leaks too.\n"),
    ]);
    assert_eq!(found(&library, "\"steam wand\" leaks"), ["a.md"]);
    assert_eq!(found(&library, "leaks -iron"), ["a.md"]);
    assert_eq!(found(&library, "-iron"), Vec::<String>::new(), "a refusal alone asks for nothing");
}

#[test]
fn a_word_most_chunks_hold_finds_nothing_on_its_own() {
    let (_dir, library) = library_of(&[
        ("kettle.md", "The kettle needs descaling.\n"),
        ("bicycle.md", "The bicycle chain needs oil.\n"),
        ("garden.md", "The garden needs water.\n"),
        ("receipt.md", "The warranty for the espresso machine.\n"),
    ]);
    let found = library.search("the espresso zeppelin", 10).unwrap();
    assert!(!found.all_words);
    let names: Vec<String> = found
        .hits
        .iter()
        .map(|found| found.hit.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["receipt.md"]);
    assert_eq!(found.hits[0].share, 0.5, "\"the\" is not counted: espresso of espresso and zeppelin");
}

#[test]
fn a_hit_carries_when_its_file_was_modified() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("notes");
    std::fs::create_dir_all(&root).unwrap();
    let note = root.join("note.md");
    std::fs::write(&note, "# Note\n\nA greenhouse.\n").unwrap();
    let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    std::fs::File::options().write(true).open(&note).unwrap().set_modified(when).unwrap();
    let mut library = Library::open_at(dir.path().join("store")).unwrap();
    library.add_source(&root, Vec::new()).unwrap();
    library.update().unwrap();
    assert_eq!(library.search("greenhouse", 1).unwrap().hits[0].hit.modified, 1_700_000_000);
}

/// Five files of three kinds in two folders, changed on days a year apart.
fn dated() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("notes");
    let files = [
        ("Papers/lease-2024.md", "# Old lease\n\nThe lease of the shed.\n", 2024),
        ("Papers/lease-2025.txt", "The lease of the garage.\n", 2025),
        ("Garden/shed.md", "# Shed\n\nThe lease is in the drawer. Paint the door green.\n", 2025),
        ("Garden/beds.md", "# Beds\n\nTomatoes by the wall.\n\n## Later\n\nPaint for the fence.\n", 2026),
        ("Garden/plan.txt", "Where the paint is kept.\n", 2023),
    ];
    for (name, text, year) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        // The first of July: no zone moves it into another year.
        let seconds = 1_719_792_000 + (year - 2024) * 365 * 86_400;
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(seconds).unwrap());
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
    }
    let mut library = Library::open_at(dir.path().join("store")).unwrap();
    library.add_source(&root, Vec::new()).unwrap();
    library.update().unwrap();
    (dir, library)
}

#[test]
fn a_search_is_narrowed_by_kind_date_and_place() {
    let (_dir, library) = dated();
    let sorted = |query: &str| {
        let mut names = found(&library, query);
        names.sort();
        names
    };
    assert_eq!(sorted("lease"), ["lease-2024.md", "lease-2025.txt", "shed.md"]);
    assert_eq!(sorted("lease type:md"), ["lease-2024.md", "shed.md"]);
    assert_eq!(sorted("lease -type:md"), ["lease-2025.txt"]);
    assert_eq!(sorted("lease date:2025"), ["lease-2025.txt", "shed.md"]);
    assert_eq!(sorted("lease date:2025 path:garden"), ["shed.md"]);
    assert_eq!(sorted("lease -path:papers"), ["shed.md"]);
    assert_eq!(sorted("lease type:pdf"), Vec::<String>::new());
    // Narrowed first, then asked for every word: the only document here that
    // says both is outside.
    let some = library.search("lease drawer path:papers", 10).unwrap();
    assert!(!some.all_words);
    assert_eq!(some.hits.len(), 2);
}

/// "paint" is said in one chunk of a file and "tomatoes" in another: what is
/// refused keeps out the file, not the chunk that says it.
#[test]
fn a_refused_word_keeps_out_every_chunk_of_its_document() {
    let (_dir, library) = dated();
    assert_eq!(found(&library, "tomatoes"), ["beds.md"]);
    assert_eq!(found(&library, "tomatoes -paint"), Vec::<String>::new());
    assert_eq!(found(&library, "lease -paint -garage"), ["lease-2024.md"]);
}

#[test]
fn with_nothing_asked_the_last_changed_come_first() {
    let (dir, library) = dated();
    let finder = library.finder().unwrap().unwrap();
    let recent = |typed: &str| {
        let answer = nooma_core::hybrid::words(&finder, &nooma_core::Question::read(typed), 3).unwrap();
        assert!(answer.hits.iter().all(|row| row.words.is_none() && row.meaning.is_none()));
        answer
            .hits
            .iter()
            .map(|row| row.hit.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(recent(""), ["beds.md", "shed.md", "lease-2025.txt"]);
    assert_eq!(recent("type:txt"), ["lease-2025.txt", "plan.txt"]);
    assert_eq!(recent("path:garden -tomatoes"), ["shed.md", "plan.txt"]);
    // The list the narrowing reads is the index's as it stands: a file
    // written since is in it, one deleted is not.
    std::fs::remove_file(dir.path().join("notes/Garden/shed.md")).unwrap();
    std::fs::write(dir.path().join("notes/new.txt"), "Something new.\n").unwrap();
    library.update().unwrap();
    assert_eq!(recent(""), ["new.txt", "beds.md", "lease-2025.txt"]);
}

/// A kept search says how many documents it has now, and how many of them
/// were changed since it was opened: the ones that hold every word, not the
/// nearest to it.
#[test]
fn a_search_is_counted_by_what_holds_all_of_it() {
    let (_dir, library) = dated();
    let finder = library.finder().unwrap().unwrap();
    let count = |typed: &str, since: i64| {
        let counted = finder.count(&nooma_core::Question::read(typed), since).unwrap().unwrap();
        (counted.found, counted.new)
    };
    let new_year_2025 = 1_735_689_600;
    assert_eq!(count("lease", new_year_2025), (3, 2));
    assert_eq!(count("lease type:md", new_year_2025), (2, 1));
    assert_eq!(count("path:garden", new_year_2025), (3, 2));
    assert_eq!(count("paint", 0), (3, 3), "said twice in one file, counted once");
    assert_eq!(count("lease zeppelin", 0), (0, 0));
    let nearest = nooma_core::Question::read("like:beds.md");
    assert!(finder.count(&nearest, 0).unwrap().is_none(), "there is always something nearest");
}
