//! What a person typed, as the half by words reads it.
//!
//! The syntax is small, and all of it is here: `"a phrase"` in quotes is
//! looked for as it stands, a `-word` with nothing before its minus is what a
//! document must not say, and everything else is words. Nothing else means
//! anything but itself. The search library's own grammar was the reader once,
//! and it read more than was meant: in *Error: no such file* the word before
//! the colon was a field to look in, one the index does not have, and the
//! word after it was lost with it; `std::path::Path` found nothing at all,
//! and an apostrophe opened a quote that never closed.
//!
//! A word cut in several by the analyzer - `re-read`, `a_b` - is a phrase of
//! its pieces. One that is a name (see [`crate::names`]) is looked for whole
//! as well, and a chunk that holds it so comes first.

use std::collections::BTreeSet;

use tantivy::query::{BooleanQuery, BoostQuery, ConstScoreQuery, Occur, PhraseQuery, Query, TermQuery};
use tantivy::schema::{Field, IndexRecordOption, Value};
use tantivy::{Searcher, TantivyDocument, Term};

use crate::error::{Error, Result};
use crate::fulltext::{self, Fields};
use crate::names;

/// What finding a name whole is worth, in times its rarity: as much as a word
/// that rare standing in a title, over and over. Less, and a chunk that holds
/// the pieces of a name apart, in its title and its headings, comes before the
/// one that holds the name; from five up the answers do not change.
const A_NAME: f32 = 6.0;

/// How many names may begin with what was typed for it still to say which.
const MOST_BEGUN: usize = 8;

/// A piece of what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    text: String,
    /// Typed in quotes.
    quoted: bool,
    /// Typed after a minus: a document must not hold it.
    unwanted: bool,
}

/// The pieces of a query, in the order they were typed.
fn parts(query: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = query.trim_start();
    while !rest.is_empty() {
        // One minus, and a letter or a quote right after it. Two are a
        // command's flag, one before a digit is a number, and one alone is a
        // dash.
        let unwanted = rest
            .strip_prefix('-')
            .is_some_and(|after| after.starts_with(|c: char| c.is_alphabetic() || c == '"'));
        if unwanted {
            rest = &rest[1..];
        }
        let quoted = rest.strip_prefix('"').and_then(|inside| inside.split_once('"'));
        let text = if let Some((phrase, after)) = quoted {
            rest = after;
            phrase
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let word = &rest[..end];
            rest = &rest[end..];
            word
        };
        parts.push(Part {
            text: text.to_string(),
            quoted: quoted.is_some(),
            unwanted,
        });
        rest = rest.trim_start();
    }
    parts
}

/// A query, ready to be asked.
#[derive(Debug)]
pub(crate) struct Asked {
    /// Every word of it in one chunk.
    pub all: Box<dyn Query>,
    /// Any of the words that tell one document from another.
    pub any: Box<dyn Query>,
    /// Those words, as the index holds them.
    pub telling: BTreeSet<String>,
    /// The names among them.
    names: Vec<Name>,
}

impl Asked {
    /// Reads a query against what the index holds. `None` when it asks for
    /// nothing: no words, or only what a document must not say.
    pub fn read(searcher: &Searcher, fields: &Fields, query: &str) -> Result<Option<Self>> {
        let parts = parts(query);
        let (unwanted, wanted): (Vec<&Part>, Vec<&Part>) = parts.iter().partition(|part| part.unwanted);
        let telling = telling(searcher, fields.body, &wanted);
        let names = names_of(searcher, fields.names, &wanted)?;
        let without: Vec<Box<dyn Query>> = unwanted.iter().filter_map(|part| anywhere(fields, &part.text)).collect();
        let ask = |parts: &[&Part], every: bool| {
            let words: Vec<Box<dyn Query>> = parts.iter().filter_map(|part| anywhere(fields, &part.text)).collect();
            if words.is_empty() {
                return None;
            }
            let word = if every { Occur::Must } else { Occur::Should };
            let mut clauses: Vec<(Occur, Box<dyn Query>)> = words.into_iter().map(|query| (word, query)).collect();
            // Beside the words, so a code typed by its beginning, which is no
            // word of any document, finds one on its own.
            clauses.extend(names.iter().map(|name| (Occur::Should, name.query())));
            clauses.extend(without.iter().map(|query| (Occur::MustNot, query.box_clone())));
            Some(Box::new(BooleanQuery::new(clauses)) as Box<dyn Query>)
        };
        let (Some(all), Some(any)) = (ask(&wanted, true), ask(&telling, false)) else {
            return Ok(None);
        };
        let mut terms = BTreeSet::new();
        for part in &telling {
            terms_of(&part.text, &mut terms);
        }
        Ok(Some(Self {
            all,
            any,
            telling: terms,
            names,
        }))
    }

    /// How much of what was asked a chunk holds, in any field a query
    /// searches: the share of its telling words, and of what is missing, as
    /// much as the names the chunk holds whole say on their own. A chunk that
    /// says `APP_MAX_BATCH_DAYS` answers a question about it whatever other
    /// words the question was put in.
    pub fn share(&self, doc: &TantivyDocument, fields: &Fields, chunks: u64) -> f32 {
        if self.telling.is_empty() {
            return 1.0;
        }
        let mut held = BTreeSet::new();
        let mut held_names = BTreeSet::new();
        for (field, _) in fields.searched() {
            for value in doc.get_all(field).filter_map(|value| value.as_str()) {
                terms_of(value, &mut held);
                if !self.names.is_empty() {
                    held_names.extend(names::names(value));
                }
            }
        }
        let words = self.telling.iter().filter(|term| held.contains(*term)).count() as f32 / self.telling.len() as f32;
        // A name is worth its rarity, out of all the names asked for - or of
        // the rarest there can be, so that one half the library holds says
        // little even alone.
        let of = self.names.iter().map(|name| name.rarity).sum::<f32>().max(rarity(1.0, chunks as f32));
        let named = self.names.iter().filter(|name| name.is_in(&held_names)).map(|name| name.rarity).sum::<f32>() / of;
        words + (1.0 - words) * named
    }
}

/// A name of the query that the index holds.
#[derive(Debug)]
struct Name {
    /// The names in the index it stands for: itself, or the longer ones it
    /// begins.
    terms: Vec<Term>,
    /// How rare it is among the chunks.
    rarity: f32,
}

impl Name {
    /// Whether it is one of the names a chunk holds, itself or as the
    /// beginning it was looked for by.
    fn is_in(&self, held: &BTreeSet<String>) -> bool {
        self.terms.iter().any(|term| term.value().as_str().is_some_and(|name| held.contains(name)))
    }

    fn query(&self) -> Box<dyn Query> {
        let any = self
            .terms
            .iter()
            .map(|term| Box::new(TermQuery::new(term.clone(), IndexRecordOption::Basic)) as Box<dyn Query>);
        Box::new(ConstScoreQuery::new(Box::new(BooleanQuery::union(any.collect())), self.rarity * A_NAME))
    }
}

/// The names among these parts, as the index holds them. A code nothing holds
/// whole is looked for by its beginning: a commit is typed by its first seven
/// characters, a key by the first pairs of its fingerprint.
fn names_of(searcher: &Searcher, field: Field, parts: &[&Part]) -> Result<Vec<Name>> {
    let typed: BTreeSet<String> = parts.iter().flat_map(|part| names::names(&part.text)).collect();
    let mut out = Vec::new();
    for typed in typed {
        let whole = Term::from_field_text(field, &typed);
        let mut held_by = searcher.doc_freq(&whole).map_err(Error::fulltext)?;
        let mut terms = Vec::new();
        if held_by > 0 {
            terms.push(whole);
        } else if names::has_a_telling_beginning(&typed) {
            for longer in beginning_with(searcher, field, &typed)? {
                let term = Term::from_field_text(field, &longer);
                held_by += searcher.doc_freq(&term).map_err(Error::fulltext)?;
                terms.push(term);
            }
        }
        if !terms.is_empty() {
            out.push(Name {
                terms,
                rarity: rarity(held_by as f32, searcher.num_docs() as f32),
            });
        }
    }
    Ok(out)
}

/// The names in the index that begin with this one, at most a few: a
/// beginning many names share says which one was meant no longer.
fn beginning_with(searcher: &Searcher, field: Field, start: &str) -> Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    for segment in searcher.segment_readers() {
        let index = segment.inverted_index(field).map_err(Error::fulltext)?;
        let mut terms = index.terms().range().ge(start).into_stream().map_err(|e| Error::fulltext(e.into()))?;
        while terms.advance() {
            let Some(term) = std::str::from_utf8(terms.key()).ok().filter(|term| term.starts_with(start)) else {
                break;
            };
            found.insert(term.to_string());
            if found.len() > MOST_BEGUN {
                return Ok(BTreeSet::new());
            }
        }
    }
    Ok(found)
}

/// How rare something `held_by` this many chunks is, as BM25 counts it.
fn rarity(held_by: f32, chunks: f32) -> f32 {
    (1.0 + (chunks - held_by + 0.5).max(0.0) / (held_by + 0.5)).ln()
}

/// A part of a query in any of the fields it is searched in, each weighing
/// what it does. `None` for one with nothing to look for in it, a dash.
fn anywhere(fields: &Fields, text: &str) -> Option<Box<dyn Query>> {
    let pieces = terms_in_order(text);
    let fields = (!pieces.is_empty()).then(|| fields.searched())?;
    let in_each = fields.into_iter().map(|(field, boost)| {
        let mut terms: Vec<Term> = pieces.iter().map(|piece| Term::from_field_text(field, piece)).collect();
        let query: Box<dyn Query> = if terms.len() == 1 {
            Box::new(TermQuery::new(terms.remove(0), IndexRecordOption::WithFreqs))
        } else {
            Box::new(PhraseQuery::new(terms))
        };
        Box::new(BoostQuery::new(query, boost)) as Box<dyn Query>
    });
    Some(Box::new(BooleanQuery::union(in_each.collect())))
}

/// The parts of a query that say something about it.
///
/// When no document holds every word, the search takes any word - and a word
/// nearly every chunk holds, *the*, *for*, *и*, then matches nearly every
/// document: a question of eight words where one is missing everywhere came
/// back as the notes that share its *the*. Such words are left out of that
/// search, and out of the count of how much of the question a chunk holds.
/// It is a judgement the library makes of itself, by counting, rather than a
/// list of stop words per language. A query made of nothing else is kept
/// whole; what has a mark in it - a code, a quote - is never left out.
fn telling<'a>(searcher: &Searcher, body: Field, parts: &[&'a Part]) -> Vec<&'a Part> {
    let common = |part: &Part| {
        let word = part.text.trim_end_matches([',', '.', ';', ':', '!', '?', '…']);
        if part.quoted || word.is_empty() || !word.chars().all(char::is_alphanumeric) {
            return false;
        }
        let mut terms = BTreeSet::new();
        terms_of(word, &mut terms);
        !terms.is_empty()
            && terms.iter().all(|term| {
                let held = searcher.doc_freq(&Term::from_field_text(body, term)).unwrap_or(0);
                held * 2 > searcher.num_docs()
            })
    };
    let kept: Vec<&Part> = parts.iter().copied().filter(|part| !common(part)).collect();
    // Dashes and dots alone say nothing either.
    if kept.iter().any(|part| !terms_in_order(&part.text).is_empty()) {
        kept
    } else {
        parts.to_vec()
    }
}

/// Every term the analyzer makes of a text.
fn terms_of(text: &str, into: &mut BTreeSet<String>) {
    into.extend(terms_in_order(text));
}

fn terms_in_order(text: &str) -> Vec<String> {
    let mut analyzer = fulltext::analyzer();
    let mut stream = analyzer.token_stream(text);
    let mut terms = Vec::new();
    while stream.advance() {
        terms.push(stream.token().text.clone());
    }
    terms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(query: &str) -> Vec<String> {
        parts(query)
            .into_iter()
            .map(|part| {
                format!(
                    "{}{}{}",
                    if part.unwanted { "not " } else { "" },
                    if part.quoted { "exactly " } else { "" },
                    part.text
                )
            })
            .collect()
    }

    #[test]
    fn a_query_is_words_unless_it_says_otherwise() {
        assert_eq!(read("  warranty  claim "), ["warranty", "claim"]);
        assert_eq!(read(r#"lease "sixty days" notice"#), ["lease", "exactly sixty days", "notice"]);
        assert_eq!(
            read(r#"espresso -grinder -"steam wand""#),
            ["espresso", "not grinder", "not exactly steam wand"]
        );
    }

    #[test]
    fn what_looks_like_syntax_is_what_it_says() {
        assert_eq!(read("Error: no such file"), ["Error:", "no", "such", "file"]);
        assert_eq!(
            read("std::path::Path don't (a OR b) title:x"),
            ["std::path::Path", "don't", "(a", "OR", "b)", "title:x"]
        );
        assert_eq!(read(r#"a "quote left open"#), ["a", "\"quote", "left", "open"]);
    }

    #[test]
    fn a_minus_is_not_always_a_refusal() {
        assert_eq!(read("run --dry-run - at -5 re-read"), ["run", "--dry-run", "-", "at", "-5", "re-read"]);
    }
}
