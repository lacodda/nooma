//! The two halves as one list.
//!
//! Neither half is the product alone. The words find the invoice by its
//! number and miss the note written in other words; the meaning finds that
//! note and blurs the number. So each is asked, and what they found is ranked
//! together: one list, one document per row, best first.
//!
//! # By rank, not by score
//!
//! A full-text score and a cosine are not on one scale - the first grows with
//! the length of the query and the rarity of its words, the second sits in a
//! narrow band that differs from model to model. What both halves do agree on
//! is order. A document earns from each half that found it a share that falls
//! with its place in that half's list - reciprocal rank fusion - and the list
//! is ordered by the sum. A document both halves found high is the strongest
//! answer there is.
//!
//! # A word in common is not an answer
//!
//! When no document holds every word of a question, the full-text half takes
//! documents holding any of them, and for a question asked in words the
//! answer does not use, those are the documents that share a word with the
//! question and nothing else - a tower crane for a dripping tap, *кран* both.
//! Ranked like the rest, they push the document the meaning found down and
//! out of sight. So the words' share of a document is weighed by how much of
//! the question its chunk holds, squared: all of it counts fully, half of it a
//! quarter. Measured on both query sets, this is what kept the answer among
//! the first ten where the questions cross languages, and it cost nothing
//! where they do not.
//!
//! Less than half of it moves nothing the meaning put in order. A question
//! asked in one language and answered in the other has decoys in its own: the
//! meaning finds them too, a little below the answer, and two words of six
//! were enough to lift them over it. Such a document keeps the place the
//! meaning gave it, and one the words alone found so comes after all of those.
//!
//! # Fresh, a little
//!
//! A note edited this week is a little more likely to be the one meant than
//! one untouched for a year, and only a little: a newer note wins a near tie,
//! never against a document that answers better. The weight falls by half
//! every thirty days.
//!
//! # One text, one row
//!
//! A note copied into another folder, or printed to a PDF, answers a search
//! as well as the note does - and a list of the same text three times is a
//! list with two answers missing from its first ten. Documents whose prints
//! say they are copies of one text (see [`crate::copies`]) are one row: the
//! copy ranked first shows the text, and names the others. They do not add
//! up: three copies of a note rank as the note does.
//!
//! The numbers are measured, not chosen: `nooma eval` over both query sets, a
//! flat region of settings that score alike, and the middle of it. There is no
//! dial for the balance between words and meaning - a dial would hand the
//! measurement to the person searching.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::fulltext::{Script, script_of_text};
use crate::library::{Hit, Matched, unix_now};
use crate::question::Question;

/// Where in a list a document stops counting for much: the `k` of
/// reciprocal rank fusion. Small, so the first places of each half matter far
/// more than the tenth.
const K: f32 = 8.0;

/// How much a place in the words' list weighs against the same place in the
/// meaning's, for a chunk that holds the whole question.
const WORDS: f32 = 1.5;

/// The least share of a question whose words move a document among those the
/// meaning found.
const HALF: f32 = 0.5;

/// What is left of the words' say below that: nothing beside a place in the
/// meaning's list, and enough to keep what the words alone found in order.
const ASIDE: f32 = 0.01;

/// How much more a document edited just now weighs than an old one.
const FRESH: f64 = 0.1;

/// Days over which the weight of freshness halves.
const HALF_LIFE_DAYS: f64 = 30.0;

/// Documents asked of each half at the least: a document the words put
/// twentieth and the meaning third belongs near the top, and is found only
/// when both lists reach that far. Thirty measured the same as fifty.
pub const CANDIDATES: usize = 30;

/// How many documents to ask each half for, to rank `limit` of them.
pub fn candidates(limit: usize) -> usize {
    limit.max(CANDIDATES)
}

/// Where a document stood in one half's list.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Place {
    /// Its rank there, from 1.
    pub rank: usize,
    /// That half's own score: a full-text score, comparable only within one
    /// search; or a cosine.
    pub score: f32,
    /// For the words: the share of the query's distinctive words its chunk
    /// holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<f32>,
}

/// A document in the one list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ranked {
    /// The chunk shown for it - from the half that ranked it higher - with
    /// the fused score: comparable within one search, not across two.
    #[serde(flatten)]
    pub hit: Hit,
    /// Where the words put it, if they found it.
    pub words: Option<Place>,
    /// Where the meaning put it, if it found it.
    pub meaning: Option<Place>,
    /// Whether the meaning alone found it in another language than the
    /// query's - told apart by alphabet, as the full-text half tells them:
    /// the row a person would otherwise not see a reason for.
    pub across: bool,
    /// Whether a link already stands between it and the document it was
    /// found by, `like:`: the others are related by what they say alone.
    pub linked: bool,
    /// The other places the same text is in, best ranked first: copies of
    /// this document the search found too, folded into its row.
    pub copies: Vec<Duplicate>,
}

/// Another place the text of a row is in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Duplicate {
    /// The file.
    pub path: PathBuf,
    /// What it is, as [`Hit::kind`] says it.
    pub kind: String,
    /// Its title.
    pub title: String,
    /// The line of the chunk found in it - where an editor opens it.
    pub line: u32,
    /// The page of that chunk, in a PDF.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// When the file was last modified, in seconds since the epoch.
    pub modified: i64,
    /// How much of its text is the row's, from 0 to 1, as the prints
    /// estimate it: one for the same text.
    pub likeness: f32,
}

/// What a search answers.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Answer {
    /// The documents, best first.
    pub hits: Vec<Ranked>,
    /// Whether the words' hits hold every word of the query; see
    /// [`Matched::all_words`].
    pub all_words: bool,
    /// The documents a `like:` named, which these are near; empty when it
    /// named none of the library's, and when nothing of the kind was asked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<std::path::PathBuf>,
}

/// One document while the halves are summed.
struct Entry {
    words: Option<(Place, Hit)>,
    meaning: Option<(Place, Hit)>,
    from_words: f32,
    from_meaning: f32,
}

/// Rank what the two halves found as one list of at most `limit`.
///
/// `meaning` is the meaning's hits, closest first, scored by cosine; empty
/// when there is no model or no vectors, and the words alone answer. `now` is
/// the time freshness is measured from, in seconds since the epoch.
pub fn fuse(words: Matched, meaning: Vec<Hit>, now: i64, limit: usize) -> Answer {
    let mut entries: HashMap<std::path::PathBuf, Entry> = HashMap::new();
    let blank = || Entry {
        words: None,
        meaning: None,
        from_words: 0.0,
        from_meaning: 0.0,
    };
    // With no meaning to put in order, the words are all the order there is.
    let alone = meaning.is_empty();
    for (i, found) in words.hits.into_iter().enumerate() {
        let place = Place {
            rank: i + 1,
            score: found.hit.score,
            share: Some(found.share),
        };
        let entry = entries.entry(found.hit.path.clone()).or_insert_with(blank);
        let say = if alone || found.share >= HALF { 1.0 } else { ASIDE };
        entry.from_words = say * WORDS * found.share * found.share / (K + place.rank as f32);
        entry.words = Some((place, found.hit));
    }
    for (i, hit) in meaning.into_iter().enumerate() {
        let place = Place {
            rank: i + 1,
            score: hit.score,
            share: None,
        };
        let entry = entries.entry(hit.path.clone()).or_insert_with(blank);
        entry.from_meaning = 1.0 / (K + place.rank as f32);
        entry.meaning = Some((place, hit));
    }

    let mut ranked: Vec<Ranked> = entries
        .into_values()
        .map(|entry| {
            let total = entry.from_words + entry.from_meaning;
            let words = entry.words.as_ref().map(|(place, _)| *place);
            let meaning = entry.meaning.as_ref().map(|(place, _)| *place);
            // The half that carried the document shows it: its chunk is the
            // one that answered, and the words' carries highlights.
            let shown = if entry.from_words >= entry.from_meaning {
                entry.words.or(entry.meaning)
            } else {
                entry.meaning.or(entry.words)
            };
            let (_, mut hit) = shown.expect("every entry was found by one half");
            hit.score = total * freshness(hit.modified, now);
            Ranked {
                hit,
                words,
                meaning,
                across: false,
                linked: false,
                copies: Vec::new(),
            }
        })
        .collect();
    // Ties go to the path, so two runs over the same library agree.
    ranked.sort_by(|a, b| b.hit.score.total_cmp(&a.hit.score).then_with(|| a.hit.path.cmp(&b.hit.path)));
    Answer {
        hits: fold_copies(ranked, limit),
        all_words: words.all_words,
        examples: Vec::new(),
    }
}

/// The rows of a ranked list with each copy folded into the row of the copy
/// ranked above it, at most `limit` rows. The whole list is read before it
/// is cut: a copy of the tenth row ranked thirtieth is still named there.
fn fold_copies(ranked: Vec<Ranked>, limit: usize) -> Vec<Ranked> {
    let mut rows: Vec<Ranked> = Vec::with_capacity(limit.min(ranked.len()));
    for candidate in ranked {
        let copy_of = candidate.hit.print.as_ref().and_then(|print| {
            rows.iter().enumerate().find_map(|(at, row)| {
                let likeness = row.hit.print.as_ref()?.likeness(print);
                (likeness >= crate::copies::COPY).then_some((at, likeness))
            })
        });
        match copy_of {
            Some((at, likeness)) => {
                let hit = candidate.hit;
                rows[at].copies.push(Duplicate {
                    path: hit.path,
                    kind: hit.kind,
                    title: hit.title,
                    line: hit.line,
                    page: hit.page,
                    modified: hit.modified,
                    likeness,
                });
            }
            None if rows.len() < limit => rows.push(candidate),
            None => {}
        }
    }
    rows
}

/// Mark the rows the meaning alone found written in another alphabet than
/// the text that was asked.
pub fn mark_across(answer: &mut Answer, asked: &str) {
    let asked = script_of_text(asked);
    if asked == Script::Other {
        return;
    }
    for ranked in &mut answer.hits {
        if ranked.meaning.is_none() || ranked.words.is_some() {
            continue;
        }
        let hit = &ranked.hit;
        let shown = format!("{} {} {}", hit.title, hit.headings.join(" "), hit.fragment);
        let found = script_of_text(&shown);
        ranked.across = found != Script::Other && found != asked;
    }
}

/// The weight of being recent: one and a tenth for a file edited now, falling
/// by half of the tenth every thirty days. A file stamped in the future - a
/// clock set wrong - counts as edited now.
fn freshness(modified: i64, now: i64) -> f32 {
    let days = (now - modified).max(0) as f64 / 86_400.0;
    (1.0 + FRESH * (-days / HALF_LIFE_DAYS).exp2()) as f32
}

/// Ask the words alone, and rank what they found as the one list ranks it:
/// what a search answers where there is no model, or no vectors yet.
pub fn words(finder: &crate::Finder, question: &Question, limit: usize) -> crate::Result<Answer> {
    if question.likes().next().is_some() {
        // Only the vectors know what is like a document.
        return Ok(Answer {
            examples: finder.examples(question)?,
            ..Answer::default()
        });
    }
    if question.words().is_empty() {
        return recent(finder, question, limit);
    }
    let words = finder.search(question, candidates(limit))?;
    Ok(fuse(words, Vec::new(), unix_now(), limit))
}

/// The documents changed last, the latest first, among those the question
/// asks for: the answer to one with no words in it, `type:pdf date:2025`, or
/// with nothing at all.
pub fn recent(finder: &crate::Finder, question: &Question, limit: usize) -> crate::Result<Answer> {
    let changed = finder.recent(question, candidates(limit))?;
    let rows = changed.into_iter().map(|hit| Ranked {
        hit,
        words: None,
        meaning: None,
        across: false,
        linked: false,
        copies: Vec::new(),
    });
    Ok(Answer {
        hits: fold_copies(rows.collect(), limit),
        all_words: true,
        examples: Vec::new(),
    })
}

/// Ask both halves and rank what they found as one list.
///
/// `meaning` is the vector index and the words of the question as a vector -
/// [`Question::words`], without what is syntax - when there are both; without
/// them the words answer alone. A question that has no need of a model
/// ([`Question::needs_model`]) takes any vector, an empty one too.
#[cfg(feature = "semantic")]
pub fn search(finder: &crate::Finder, meaning: Option<(&crate::SemanticIndex, &[f32])>, question: &Question, limit: usize) -> crate::Result<Answer> {
    let asked = question.words();
    let Some((index, vector)) = meaning else {
        return words(finder, question, limit);
    };
    if question.likes().next().is_some() {
        return like(finder, index, question, limit);
    }
    if asked.is_empty() {
        return recent(finder, question, limit);
    }
    let wanted = candidates(limit);
    let words = finder.search(question, wanted)?;
    let close = index.hits(finder, vector, wanted, &finder.kept_by(question)?)?;
    let mut answer = fuse(words, close, unix_now(), limit);
    mark_across(&mut answer, &asked);
    Ok(answer)
}

/// The documents nearest to one of the library by all that it says: what
/// `like:lease.pdf` asks for, among those the rest of the question keeps.
///
/// The middle of the document's own vectors is looked for as a passage is.
/// Comparing two documents passage by passage was measured against the links
/// people had made between theirs: it costs a search for each passage and
/// finds hardly more of them (`docs/adr/0017-like-a-document.md`).
#[cfg(feature = "semantic")]
fn like(finder: &crate::Finder, index: &crate::SemanticIndex, question: &Question, limit: usize) -> crate::Result<Answer> {
    let examples = finder.examples(question)?;
    let Some(vector) = index.middle(&examples)? else {
        return Ok(Answer { examples, ..Answer::default() });
    };
    let kept = finder.kept_by(question)?;
    let close = index.hits(finder, &vector, candidates(limit), &|path| {
        kept(path) && !examples.iter().any(|example| example == path)
    })?;
    let mut answer = fuse(Matched::default(), close, unix_now(), limit);

    let first: Vec<(std::path::PathBuf, u32)> = examples.iter().map(|path| (path.clone(), 1)).collect();
    let said = finder
        .chunks(&first)?
        .into_iter()
        .flatten()
        .map(|hit| format!("{} {}", hit.title, hit.fragment));
    mark_across(&mut answer, &said.collect::<Vec<_>>().join(" "));

    let mut linking = std::collections::HashSet::new();
    for example in &examples {
        linking.extend(finder.linkers(example)?);
    }
    for row in &mut answer.hits {
        row.linked = linking.contains(&row.hit.path) || finder.linkers(&row.hit.path)?.iter().any(|linker| examples.contains(linker));
    }
    answer.examples = examples;
    // Each holds the words typed beside the document, or none were typed.
    answer.all_words = true;
    Ok(answer)
}

/// The documents that say what a passage says, ranked as [`search`] ranks:
/// only the meaning answers - a paragraph's words are not a query - and
/// freshness weighs as it does there. `passage` is the text `vector` was
/// read from; `skip` leaves out the file it came from.
#[cfg(feature = "semantic")]
pub fn similar(
    finder: &crate::Finder,
    index: &crate::SemanticIndex,
    passage: &str,
    vector: &[f32],
    limit: usize,
    skip: Option<&std::path::Path>,
) -> crate::Result<Answer> {
    let close = index.hits(finder, vector, candidates(limit), &|path| skip.is_none_or(|skip| path != skip))?;
    let mut answer = fuse(Matched::default(), close, unix_now(), limit);
    mark_across(&mut answer, passage);
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::library::WordHit;

    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    fn hit(name: &str, score: f32, modified: i64) -> Hit {
        Hit {
            path: PathBuf::from(format!("/notes/{name}.md")),
            kind: "markdown".to_string(),
            title: name.to_string(),
            headings: Vec::new(),
            line: 1,
            page: None,
            recognized: false,
            fragment: format!("{name} fragment"),
            highlights: Vec::new(),
            closest: None,
            tags: Vec::new(),
            modified,
            score,
            print: None,
        }
    }

    /// Notes edited a year ago: old enough that freshness says nothing.
    fn old(name: &str) -> Hit {
        hit(name, 1.0, NOW - 365 * DAY)
    }

    fn words(hits: &[(Hit, f32)], all_words: bool) -> Matched {
        Matched {
            hits: hits
                .iter()
                .map(|(hit, share)| WordHit {
                    hit: hit.clone(),
                    share: *share,
                })
                .collect(),
            all_words,
        }
    }

    fn order(answer: &Answer) -> Vec<&str> {
        answer.hits.iter().map(|ranked| ranked.hit.title.as_str()).collect()
    }

    #[test]
    fn a_document_both_halves_found_comes_first_once() {
        let answer = fuse(
            words(&[(old("receipt"), 1.0), (old("both"), 1.0)], true),
            vec![old("note"), old("both")],
            NOW,
            10,
        );
        assert_eq!(order(&answer)[0], "both");
        assert_eq!(answer.hits.len(), 3, "one row per document");
        let both = &answer.hits[0];
        assert_eq!(both.words.map(|p| p.rank), Some(2));
        assert_eq!(both.meaning.map(|p| p.rank), Some(2));
        assert!(answer.all_words);
    }

    /// The tower crane for the dripping tap: no note holds the whole
    /// question, the words' first is a note that shares one word of six with
    /// it, and the meaning's first is the answer. The answer leads.
    #[test]
    fn a_word_in_common_counts_for_little_against_the_meaning() {
        let answer = fuse(
            words(&[(old("crane"), 1.0 / 6.0), (old("tap"), 2.0 / 6.0)], false),
            vec![old("tap"), old("crane")],
            NOW,
            10,
        );
        assert_eq!(order(&answer), ["tap", "crane"]);
        assert!(!answer.all_words);
    }

    /// The question is in one language and its answer in the other: a note in
    /// the question's own holds two words of five of it, and the meaning puts
    /// that note third. It stays third.
    #[test]
    fn less_than_half_a_question_moves_nothing_the_meaning_ordered() {
        let meaning = || vec![old("answer"), old("near"), old("decoy")];
        let answer = fuse(words(&[(old("decoy"), 0.4), (old("words only"), 0.4)], false), meaning(), NOW, 10);
        assert_eq!(order(&answer), ["answer", "near", "decoy", "words only"]);
        // Half of it is a reason.
        let answer = fuse(words(&[(old("decoy"), 0.5)], false), meaning(), NOW, 10);
        assert_eq!(order(&answer), ["decoy", "answer", "near"]);
    }

    /// Without the meaning a small share is all there is to order by.
    #[test]
    fn the_words_alone_keep_their_order() {
        let answer = fuse(words(&[(old("z"), 0.4), (old("a"), 0.2)], false), Vec::new(), NOW, 10);
        assert_eq!(order(&answer), ["z", "a"]);
        assert!(answer.hits[0].hit.score > 0.01, "{}", answer.hits[0].hit.score);
    }

    /// And a chunk that holds the whole question - a code, a name - wins
    /// over what the meaning merely put first.
    #[test]
    fn a_chunk_holding_every_word_leads_the_meaning_s_first() {
        // Named to sort first, so a tie would put it first.
        let answer = fuse(words(&[(old("invoice"), 1.0)], true), vec![old("agenda")], NOW, 10);
        assert_eq!(order(&answer), ["invoice", "agenda"]);
    }

    /// Two documents found as well as each other, crossed: the one edited
    /// this week goes first, the year-old one second.
    #[test]
    fn a_fresh_note_wins_a_near_tie() {
        let fresh = hit("fresh", 1.0, NOW - 2 * DAY);
        let answer = fuse(words(&[(old("stale"), 1.0), (fresh.clone(), 1.0)], true), vec![fresh, old("stale")], NOW, 10);
        assert_eq!(order(&answer), ["fresh", "stale"]);
    }

    /// And never more than a near tie: a note edited a minute ago that only
    /// the meaning found, fifth, passes the fourth and no more.
    #[test]
    fn freshness_does_not_outweigh_an_answer() {
        let answer = fuse(
            words(&[(old("answer"), 1.0)], true),
            vec![old("answer"), old("b"), old("c"), old("d"), hit("new", 1.0, NOW - 60)],
            NOW,
            10,
        );
        assert_eq!(order(&answer), ["answer", "b", "c", "new", "d"]);
    }

    /// The chunk shown is the one the stronger half found: the words' with
    /// its highlights when they carried the document, the meaning's when it
    /// did.
    #[test]
    fn the_half_that_carried_a_document_shows_it() {
        let mut by_words = old("doc");
        by_words.line = 3;
        by_words.highlights.push(0..3);
        let mut by_meaning = old("doc");
        by_meaning.line = 40;

        let carried_by_words = fuse(words(&[(by_words.clone(), 1.0)], true), vec![old("x"), by_meaning.clone()], NOW, 10);
        let doc = carried_by_words.hits.iter().find(|r| r.hit.title == "doc").unwrap();
        assert_eq!((doc.hit.line, doc.hit.highlights.len()), (3, 1));

        let carried_by_meaning = fuse(words(&[(old("y"), 1.0), (old("z"), 1.0), (by_words, 0.5)], false), vec![by_meaning], NOW, 10);
        let doc = carried_by_meaning.hits.iter().find(|r| r.hit.title == "doc").unwrap();
        assert_eq!(doc.hit.line, 40);
    }

    #[test]
    fn the_limit_holds_and_ties_go_to_the_path() {
        let answer = fuse(Matched::default(), vec![old("b"), old("a")], NOW, 1);
        assert_eq!(order(&answer), ["b"], "different ranks are not a tie");
        // Chunks holding none of the distinctive words weigh nothing alike.
        let tied = fuse(words(&[(old("b"), 0.0), (old("a"), 0.0), (old("c"), 0.0)], false), Vec::new(), NOW, 10);
        assert_eq!(order(&tied), ["a", "b", "c"]);
    }

    /// A row only the meaning found, written in the other alphabet, is
    /// marked; one the words found too, or one in the query's alphabet, is
    /// not.
    #[test]
    fn a_row_found_across_languages_is_marked() {
        let mut russian = old("чай");
        russian.fragment = "Зелёный чай заваривают водой около восьмидесяти градусов.".to_string();
        let mut english = old("kettle");
        english.fragment = "Descale the kettle with citric acid.".to_string();
        let mut both = old("both");
        both.fragment = "Descale both.".to_string();
        let mut answer = fuse(words(&[(both.clone(), 1.0)], true), vec![russian, english, both], NOW, 10);
        mark_across(&mut answer, "как убрать накипь");
        let across = |answer: &Answer, title: &str| answer.hits.iter().find(|r| r.hit.title == title).unwrap().across;
        assert!(across(&answer, "kettle"));
        assert!(!across(&answer, "чай"), "the query's own alphabet");
        assert!(!across(&answer, "both"), "the words found it too");

        mark_across(&mut answer, "2026-10-12");
        assert!(across(&answer, "kettle"), "a query of no alphabet leaves the marks as they were");
    }

    /// A note with this text: copies of one text share it.
    fn written(name: &str, text: &str) -> Hit {
        let mut hit = old(name);
        hit.print = crate::copies::Print::of_text(text);
        hit
    }

    const KETTLE: &str = "Descale the kettle once a month: fill it with water and two spoons of citric acid, boil, \n        leave it for an hour, pour it out and boil clean water twice before making tea again.";
    const LEASE: &str = "The warehouse lease runs three years from March; rent is paid quarterly in advance, and \n        either side may end it with six months of notice in writing.";

    /// The note, its copy in another folder and the PDF made from it are one
    /// row, shown by the copy ranked first and naming the other two; the
    /// rows after it move up, and the limit counts rows.
    #[test]
    fn copies_of_one_text_are_one_row() {
        let answer = fuse(
            words(
                &[
                    (written("kettle", KETTLE), 1.0),
                    (written("kettle-copy", KETTLE), 1.0),
                    (written("lease", LEASE), 1.0),
                ],
                true,
            ),
            vec![
                written("kettle", KETTLE),
                written("kettle-copy", KETTLE),
                written("kettle-pdf", &format!("{KETTLE} 1")),
                written("lease", LEASE),
                old("other"),
            ],
            NOW,
            3,
        );
        assert_eq!(order(&answer), ["kettle", "lease", "other"]);
        let copies: Vec<(&str, bool)> = answer.hits[0].copies.iter().map(|copy| (copy.title.as_str(), copy.likeness == 1.0)).collect();
        assert_eq!(copies, [("kettle-copy", true), ("kettle-pdf", false)]);
        assert!(answer.hits[1].copies.is_empty());
    }

    /// A copy ranked past the limit is still named in the row it belongs to.
    #[test]
    fn a_copy_past_the_limit_is_still_named() {
        let answer = fuse(
            Matched::default(),
            vec![written("kettle", KETTLE), written("lease", LEASE), written("kettle-old", KETTLE)],
            NOW,
            2,
        );
        assert_eq!(order(&answer), ["kettle", "lease"]);
        assert_eq!(answer.hits[0].copies.len(), 1);
    }

    /// Documents without a print - with no words to read - are no one's copy,
    /// however alike their titles.
    #[test]
    fn a_document_without_a_print_is_its_own_row() {
        let answer = fuse(Matched::default(), vec![old("scan-a"), old("scan-b")], NOW, 10);
        assert_eq!(answer.hits.len(), 2);
        assert!(answer.hits.iter().all(|ranked| ranked.copies.is_empty()));
    }

    #[test]
    fn freshness_halves_over_its_half_life_and_never_exceeds_a_tenth() {
        assert!((freshness(NOW, NOW) - 1.1).abs() < 1e-6);
        assert!((freshness(NOW - 30 * DAY, NOW) - 1.05).abs() < 1e-6);
        assert!((freshness(NOW + DAY, NOW) - 1.1).abs() < 1e-6, "a clock set wrong is not a bonus");
        assert!(freshness(0, NOW) < 1.0001);
    }
}
