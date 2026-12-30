//! Names: the words that are one word only while they are whole.
//!
//! `APP_STARTUP_REPORT`, `bluebell-mini-5`, `e4:5f:01:00:9c:be`. Cut the way
//! prose is cut - at everything that is not a letter or a digit - the first is
//! *app*, *startup* and *report*, words any page may hold, and the last is
//! six scraps of two characters. A person who types one of these is not
//! describing a document, they are naming what is in it, and the document that
//! says exactly that is the answer.
//!
//! So a chunk is indexed twice: by its words, and by its names, each kept as
//! written but for its case. What makes a name is its shape alone - letters
//! and digits held together by the marks names are held together by, or a code
//! that mixes the two - and the same rule reads a chunk and a query, so what
//! was stored is what is looked for.
//!
//! Words joined by a hyphen alone are not names: *read-only*, *из-за*. There
//! is no end to them, each is rare, and none says more than its words do. Past
//! that no list says which names matter. `readme.md` is in half the library,
//! `customfield_12345` in one note: how rare a name is says what finding it is
//! worth, and the library knows that by counting.

use std::collections::BTreeSet;

/// The marks that hold a name together: snake, kebab, `a:b`, `a.b`, paths,
/// `name@version`, `Ctrl+K`.
const JOINERS: [char; 8] = ['_', '-', ':', '.', '/', '\\', '@', '+'];

/// The most marks in a row a name is still held together over: `std::path`,
/// `a://b`. Three dots are an ellipsis, not a mark, whatever stands around it.
const JOINERS_IN_A_ROW: usize = 3;

/// A longer one is a blob or a minified line, not something typed; the
/// fingerprint of a SHA-256 key, written out with its colons, is 95.
const LONGEST: usize = 128;

/// Digits in a row that are a number somebody was given - a tax id, an order,
/// a phone - and not a year or a count.
const NUMBER: usize = 5;

/// A name shorter than this is not looked for by its beginning: the start of a
/// commit, of a key's fingerprint, says which one it is; the start of a word
/// says nothing.
const SHORTEST_BEGINNING: usize = 7;

/// Every name a text holds, lowercased, once each. A path gives itself and
/// every step of it that is a name too: `docs/guides/jira-inbox.md` is found
/// by `jira-inbox.md`.
pub fn names(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for run in (Runs { rest: text }) {
        keep(run, &mut out);
        if run.contains(['/', '\\']) {
            for step in run.split(['/', '\\']) {
                keep(step.trim_matches(JOINERS), &mut out);
            }
        }
    }
    out
}

/// Whether a name may be looked for by its beginning: long enough, and a code
/// - with a digit in it - rather than a word.
pub fn has_a_telling_beginning(name: &str) -> bool {
    name.chars().count() >= SHORTEST_BEGINNING && name.contains(|c: char| c.is_ascii_digit())
}

fn keep(run: &str, into: &mut BTreeSet<String>) {
    if is_name(run) {
        into.insert(run.to_lowercase().replace('ё', "е"));
    }
}

fn is_name(run: &str) -> bool {
    if run.is_empty() || run.chars().count() > LONGEST {
        return false;
    }
    let digits = run.chars().filter(char::is_ascii_digit).count();
    if !run.contains(JOINERS) {
        // `AU7090`, `x86`; or a number long enough to be somebody's.
        return digits >= NUMBER || (digits > 0 && run.chars().any(char::is_alphabetic) && run.chars().count() > 2);
    }
    let parts: Vec<&str> = run.split(JOINERS).filter(|part| !part.is_empty()).collect();
    let joined_by = |mark: char| run.chars().all(|c| c == mark || !JOINERS.contains(&c));
    let numeral = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    let word = |part: &str| part.chars().all(char::is_alphabetic);
    if parts.iter().all(|part| numeral(part)) {
        // A date, an address, a version of three parts; not a time, a score,
        // a fraction.
        return digits >= NUMBER || parts.len() > 2;
    }
    if joined_by('-') {
        // *read-only*, *из-за*, *10-minute* are words, as many as anyone cares
        // to join.
        return !(parts[1..].iter().all(|part| word(part)) && (word(parts[0]) || numeral(parts[0])));
    }
    if joined_by('/') {
        // *и/или*, *w/o*; `owner/repo` is a name.
        return parts.len() > 2 || parts.iter().all(|part| part.chars().count() > 1);
    }
    // *e.g.*, *т.е.*
    !(joined_by('.') && parts.iter().all(|part| part.chars().count() == 1))
}

/// The runs of a text: letters and digits, and the marks between them that
/// hold a name together.
struct Runs<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Runs<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let start = self.rest.find(char::is_alphanumeric)?;
        let text = &self.rest[start..];
        // Where the run ends for sure, and the marks met since.
        let mut end = 0;
        let mut marks = 0;
        let mut last = ' ';
        for (at, c) in text.char_indices() {
            if c.is_alphanumeric() {
                end = at + c.len_utf8();
                marks = 0;
            } else if JOINERS.contains(&c) && marks < JOINERS_IN_A_ROW && !(c == '.' && last == '.') {
                marks += 1;
            } else {
                break;
            }
            last = c;
        }
        self.rest = &text[end..];
        Some(&text[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Vec<String> {
        names(text).into_iter().collect()
    }

    #[test]
    fn a_name_is_kept_whole_and_without_its_case() {
        assert_eq!(of("APP_STARTUP_REPORT=1 prints it"), ["app_startup_report"]);
        assert_eq!(of("ask bluebell-mini-5, or (e4:5F:01:00:9c:be)."), ["bluebell-mini-5", "e4:5f:01:00:9c:be"]);
        assert_eq!(of("std::path::Path, vue@latest и Ctrl+K"), ["ctrl+k", "std::path::path", "vue@latest"]);
        assert_eq!(of("`--dry-run`, _подчёркнуто_, **mcp-сервёр_2**"), ["mcp-сервер_2"]);
    }

    #[test]
    fn prose_has_no_names() {
        assert!(of("The warranty lasts two years. Гарантия - два года; see page 12, or 2026.").is_empty());
        assert!(of("Wait...what? Да...нет").is_empty(), "an ellipsis holds nothing together");
        assert!(of("... -- :: __ /").is_empty());
    }

    #[test]
    fn words_a_hyphen_joins_are_words() {
        assert!(of("read-only, из-за, a 10-minute 80-х walk, state-of-the-art").is_empty());
        assert_eq!(of("utf-8 on an rtx-4090"), ["rtx-4090", "utf-8"]);
        assert!(of("w/o, и/или, e.g. this, т.е. то, 24/7 at 10:30, 1.5 of 2-3").is_empty());
        assert_eq!(
            of("src/pages/main on 2026-12-29, 1.4.0 at 10.0.0.7, acme/gizmo"),
            ["1.4.0", "10.0.0.7", "2026-12-29", "acme/gizmo", "src/pages/main"]
        );
    }

    #[test]
    fn a_code_needs_no_marks() {
        assert_eq!(of("tax id 7743013902, model AU7090, an x86 box"), ["7743013902", "au7090", "x86"]);
        assert!(of("in 2026 the 12 of 1500").is_empty(), "years and counts are numbers");
    }

    #[test]
    fn a_path_is_found_by_its_steps() {
        assert_eq!(
            of(r"docs/guides/jira-inbox.md and C:\notes\backup_2026.txt"),
            [r"backup_2026.txt", r"c:\notes\backup_2026.txt", "docs/guides/jira-inbox.md", "jira-inbox.md"]
        );
    }

    #[test]
    fn a_blob_is_not_a_name() {
        assert!(of(&format!("{}-1", "a".repeat(LONGEST))).is_empty());
    }

    #[test]
    fn the_start_of_a_code_tells_which_one_it_is() {
        assert!(has_a_telling_beginning("2c724f8"));
        assert!(has_a_telling_beginning("63:18:39:a0:5d:5e"));
        assert!(!has_a_telling_beginning("read-only"), "a word");
        assert!(!has_a_telling_beginning("v0.19"), "too short to be one of a kind");
    }
}
