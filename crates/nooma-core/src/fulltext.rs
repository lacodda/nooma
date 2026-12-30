//! The exact half of the hybrid: a `tantivy` index over document chunks.
//!
//! "Exact" means the words of the query occur in the text — not that they
//! occur letter for letter. A search for *договоры* has to find *договор*, and
//! *warranties* has to find *warranty*, or the half that exists to be reliable
//! misses the document a person knows is there. So every word is stemmed, in
//! Russian or in English, before it is stored and before it is looked up.
//!
//! # Which language a word is in
//!
//! Decided per word, by its alphabet: a word with a Cyrillic letter is
//! Russian, a word with a Latin letter is English, anything else — numbers,
//! codes, other scripts — is kept as written. Deciding per chunk would be the
//! usual shortcut and the wrong one here: a Russian note is full of English
//! names and terms, and stemming those with the Russian rules leaves them
//! unfindable by their own spelling. Per word, both halves of a mixed sentence
//! are right. `ё` is folded to `е` first, since people type either and mean
//! the same letter.
//!
//! This is the lesson `rigger` paid for with SQLite FTS5, which has no Russian
//! stemmer at all: a bare Russian word there finds only its own form.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ops::Range;

use tantivy::schema::{FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions};
use tantivy::tokenizer::{LowerCaser, RemoveLongFilter, SimpleTokenizer, TextAnalyzer, Token, TokenFilter, TokenStream, Tokenizer};

/// The name the analyzer is registered under, and stored in the schema by.
pub const ANALYZER: &str = "nooma";

/// Words longer than this are dropped rather than indexed: a base64 blob or a
/// minified line is not something anyone types into a search field.
const LONGEST_WORD: usize = 48;

/// The analyzer every text field is indexed and queried with.
pub fn analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(RemoveLongFilter::limit(LONGEST_WORD))
        .filter(LowerCaser)
        .filter(ScriptStemmer)
        .build()
}

/// Where the words of a text that are these terms are, as byte ranges in
/// order. The text is cut and stemmed as the index cuts it, so a text that
/// says *договоры* is marked for a query that said *договор*: the marks a
/// search result shows, over a whole chunk rather than its fragment.
pub fn marks(text: &str, terms: &BTreeSet<String>) -> Vec<Range<usize>> {
    if terms.is_empty() {
        return Vec::new();
    }
    let mut analyzer = analyzer();
    let mut stream = analyzer.token_stream(text);
    let mut out = Vec::new();
    while stream.advance() {
        let token = stream.token();
        if terms.contains(&token.text) {
            out.push(token.offset_from..token.offset_to);
        }
    }
    out
}

/// The fields of a chunk in the index.
#[derive(Debug, Clone, Copy)]
pub struct Fields {
    /// The file's absolute path: stored, and the term a file's chunks are
    /// deleted by.
    pub path: Field,
    /// `markdown`, `text` or `pdf`.
    pub kind: Field,
    /// The document's title.
    pub title: Field,
    /// Other names from frontmatter.
    pub aliases: Field,
    /// The headings above the chunk, one value each.
    pub headings: Field,
    /// The chunk's text.
    pub body: Field,
    /// The document's tags, one value each.
    pub tags: Field,
    /// The notes the document links to.
    pub links: Field,
    /// The titles of the notes that link to this document.
    pub backlinks: Field,
    /// The files that link to this document, as their paths: on its first
    /// chunk only.
    pub linkers: Field,
    /// The names the chunk holds in any of the fields above, each whole: see
    /// [`crate::names`].
    pub names: Field,
    /// How many notes link to this document: a signal, not text.
    pub backlink_count: Field,
    /// The 1-based line the chunk starts on: fast, so a file's chunks are
    /// put in order by it without being read.
    pub line: Field,
    /// The 1-based page the chunk is on; a PDF's chunks have one, no other.
    pub page: Field,
    /// 1 when the chunk's text was read by OCR out of a picture; absent
    /// otherwise.
    pub recognized: Field,
    /// When the file was last modified, in seconds since the epoch.
    pub modified: Field,
    /// The print of the document's text, the same on each of its chunks: see
    /// [`crate::copies`]. Absent for a document with no words.
    pub print: Field,
}

impl Fields {
    /// The schema, and the fields in it.
    pub fn schema() -> (Schema, Self) {
        let mut builder = Schema::builder();
        let indexed = TextOptions::default().set_indexing_options(
            TextFieldIndexing::default()
                .set_tokenizer(ANALYZER)
                .set_index_option(IndexRecordOption::WithFreqsAndPositions),
        );
        // Every searched field is stored too: how much of a query a chunk
        // holds is counted over all of them.
        let stored = indexed.set_stored();
        let fields = Self {
            path: builder.add_text_field("path", STRING | STORED | FAST),
            kind: builder.add_text_field("kind", STRING | STORED | FAST),
            title: builder.add_text_field("title", stored.clone()),
            aliases: builder.add_text_field("aliases", stored.clone()),
            headings: builder.add_text_field("headings", stored.clone()),
            body: builder.add_text_field("body", stored.clone()),
            tags: builder.add_text_field("tags", stored.clone()),
            links: builder.add_text_field("links", stored.clone()),
            backlinks: builder.add_text_field("backlinks", stored),
            linkers: builder.add_text_field("linkers", STORED),
            names: builder.add_text_field("names", STRING),
            backlink_count: builder.add_u64_field("backlink_count", FAST),
            line: builder.add_u64_field("line", STORED | INDEXED | FAST),
            page: builder.add_u64_field("page", STORED),
            recognized: builder.add_u64_field("recognized", STORED),
            modified: builder.add_u64_field("modified", STORED | FAST),
            print: builder.add_bytes_field("print", STORED),
        };
        (builder.build(), fields)
    }

    /// Look the fields up by name in a schema read back from disk.
    pub fn from_schema(schema: &Schema) -> tantivy::Result<Self> {
        let get = |name: &str| schema.get_field(name);
        Ok(Self {
            path: get("path")?,
            kind: get("kind")?,
            title: get("title")?,
            aliases: get("aliases")?,
            headings: get("headings")?,
            body: get("body")?,
            tags: get("tags")?,
            links: get("links")?,
            backlinks: get("backlinks")?,
            linkers: get("linkers")?,
            names: get("names")?,
            backlink_count: get("backlink_count")?,
            line: get("line")?,
            page: get("page")?,
            recognized: get("recognized")?,
            modified: get("modified")?,
            print: get("print")?,
        })
    }

    /// The fields a query is matched against, and how much a match in each
    /// weighs. A word in the title says more about what a document is than
    /// the same word somewhere in its body; a word in a linking note's title
    /// says a little.
    pub fn searched(&self) -> [(Field, f32); 7] {
        [
            (self.title, 3.0),
            (self.aliases, 3.0),
            (self.headings, 2.0),
            (self.tags, 2.0),
            (self.body, 1.0),
            (self.links, 1.0),
            (self.backlinks, 0.5),
        ]
    }
}

/// The alphabet a word is written in, for the purpose of stemming it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// Russian, as far as the stemmer is concerned.
    Cyrillic,
    /// English, likewise.
    Latin,
    /// Numbers, codes, other alphabets: kept as written.
    Other,
}

/// The alphabet most words of a text are written in, counting Cyrillic and
/// Latin words; `Other` when it has neither. Decided by words, as stemming
/// is: a Russian note full of English names is still a Russian note.
pub fn script_of_text(text: &str) -> Script {
    let (mut cyrillic, mut latin) = (0usize, 0usize);
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        match script_of(word) {
            Script::Cyrillic => cyrillic += 1,
            Script::Latin => latin += 1,
            Script::Other => {}
        }
    }
    match (cyrillic, latin) {
        (0, 0) => Script::Other,
        _ if cyrillic >= latin => Script::Cyrillic,
        _ => Script::Latin,
    }
}

fn script_of(word: &str) -> Script {
    let mut latin = false;
    for c in word.chars() {
        if matches!(c, '\u{0400}'..='\u{04FF}') {
            return Script::Cyrillic;
        }
        latin |= c.is_ascii_alphabetic();
    }
    if latin { Script::Latin } else { Script::Other }
}

/// Stems each word by the rules of its own alphabet. Words are expected to be
/// lowercased already.
#[derive(Debug, Clone, Copy)]
pub struct ScriptStemmer;

impl TokenFilter for ScriptStemmer {
    type Tokenizer<T: Tokenizer> = ScriptStemmerFilter<T>;

    fn transform<T: Tokenizer>(self, tokenizer: T) -> ScriptStemmerFilter<T> {
        ScriptStemmerFilter { inner: tokenizer }
    }
}

/// The tokenizer [`ScriptStemmer`] wraps around another.
#[derive(Clone)]
pub struct ScriptStemmerFilter<T> {
    inner: T,
}

impl<T: Tokenizer> Tokenizer for ScriptStemmerFilter<T> {
    type TokenStream<'a> = ScriptStemmerStream<T::TokenStream<'a>>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        ScriptStemmerStream {
            tail: self.inner.token_stream(text),
            russian: frostem::Stemmer::new(frostem::Algorithm::Russian),
            english: frostem::Stemmer::new(frostem::Algorithm::English),
        }
    }
}

/// The stream [`ScriptStemmerFilter`] produces.
pub struct ScriptStemmerStream<T> {
    tail: T,
    russian: frostem::Stemmer,
    english: frostem::Stemmer,
}

impl<T: TokenStream> TokenStream for ScriptStemmerStream<T> {
    fn advance(&mut self) -> bool {
        if !self.tail.advance() {
            return false;
        }
        let token = self.tail.token_mut();
        let stemmed = match script_of(&token.text) {
            Script::Cyrillic => {
                let folded = token.text.replace('ё', "е");
                match self.russian.stem(&folded) {
                    Cow::Borrowed(stem) => stem.to_string(),
                    Cow::Owned(stem) => stem,
                }
            }
            Script::Latin => self.english.stem(&token.text).into_owned(),
            Script::Other => return true,
        };
        token.text = stemmed;
        true
    }

    fn token(&self) -> &Token {
        self.tail.token()
    }

    fn token_mut(&mut self) -> &mut Token {
        self.tail.token_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(text: &str) -> Vec<String> {
        let mut analyzer = analyzer();
        let mut stream = analyzer.token_stream(text);
        let mut out = Vec::new();
        while stream.advance() {
            out.push(stream.token().text.clone());
        }
        out
    }

    #[test]
    fn russian_forms_of_a_word_share_a_stem() {
        assert_eq!(terms("договор"), terms("договоры"));
        assert_eq!(terms("договор"), terms("договоров"));
        assert_eq!(terms("гарантия"), terms("гарантии"));
    }

    #[test]
    fn english_forms_of_a_word_share_a_stem() {
        assert_eq!(terms("warranty"), terms("warranties"));
        assert_eq!(terms("claim"), terms("claimed"));
    }

    /// The reason for deciding per word: an English term inside Russian text
    /// is stemmed as English, and a Russian word beside it as Russian.
    #[test]
    fn a_mixed_sentence_stems_each_word_by_its_alphabet() {
        assert_eq!(terms("гарантии warranties"), [terms("гарантия"), terms("warranty")].concat());
    }

    #[test]
    fn yo_and_ye_are_one_letter() {
        assert_eq!(terms("ёлка"), terms("елка"));
        assert_eq!(terms("Ёжик"), terms("ежик"));
    }

    #[test]
    fn case_does_not_matter() {
        assert_eq!(terms("Договор"), terms("ДОГОВОР"));
        assert_eq!(terms("Espresso"), terms("espresso"));
    }

    #[test]
    fn numbers_and_codes_are_kept_as_written() {
        assert_eq!(terms("INV-2025-0114"), vec!["inv", "2025", "0114"]);
    }

    /// The stems the stored index was built with. A stemmer that cuts these
    /// words otherwise has new rules, and the index is built again by them:
    /// raise `FULLTEXT_FORMAT_VERSION` along with it, then these stems.
    #[test]
    fn the_rules_are_the_ones_the_index_was_built_by() {
        let pairs = [
            ("договоров", "договор"),
            ("гарантийного", "гарантийн"),
            ("обслуживания", "обслуживан"),
            ("ремонтировать", "ремонтирова"),
            ("added", "add"),
            ("evenings", "evening"),
            ("organic", "organic"),
            ("organizations", "organiz"),
            ("warranties", "warranti"),
        ];
        for (word, stem) in pairs {
            assert_eq!(terms(word), vec![stem], "{word}");
        }
    }

    #[test]
    fn a_word_is_marked_in_any_of_its_forms() {
        let text = "Договоры гарантии; the warranties, the ДОГОВОР.";
        let wanted: BTreeSet<String> = terms("договор warranty").into_iter().collect();
        let marked: Vec<&str> = marks(text, &wanted).into_iter().map(|range| &text[range]).collect();
        assert_eq!(marked, ["Договоры", "warranties", "ДОГОВОР"]);
        assert!(marks(text, &BTreeSet::new()).is_empty());
    }

    #[test]
    fn a_blob_is_not_a_word() {
        assert!(terms(&"a".repeat(LONGEST_WORD + 1)).is_empty());
    }
}
