//! What a person typed, read once for both halves of the search.
//!
//! The syntax is small, and all of it is here. Everything is words but:
//!
//! - `"a phrase"` in quotes, looked for as it stands;
//! - `-word` and `-"a phrase"`, what a document must not say;
//! - `type:pdf`, `date:2025`, `path:Papers`, what a document must be - or
//!   must not, with a minus before it;
//! - `like:lease.pdf`, a document of the library to find more of.
//!
//! What is not one of these means nothing but itself. An operator is a name
//! from that list with a value it knows right after the colon, so *Error: no
//! such file* is four words, and so is `type:` before a space, or `type:` of
//! something no document is.
//!
//! # One operator twice
//!
//! Two of a kind are either - `type:pdf type:docx` is the PDFs and the Word
//! documents - and two of different kinds are both. What is refused is
//! refused whatever else is asked. Two `like:` are the documents between the
//! two.

use std::ops::Range;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{ToSpan, ZonedDateTime};
use serde::Serialize;

use crate::document::DocKind;

/// A query, read: its words, and what narrows the documents they are looked
/// for in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Question {
    /// The words and the phrases, in the order they were typed.
    pub(crate) parts: Vec<Part>,
    /// The operators, in the order they were typed.
    pub operators: Vec<Operator>,
}

/// A word or a phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    pub text: String,
    /// Typed in quotes.
    pub quoted: bool,
    /// Typed after a minus: a document must not hold it.
    pub refused: bool,
}

/// One operator of a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Operator {
    /// What it asks of a document.
    #[serde(flatten)]
    pub by: By,
    /// Typed after a minus: the document must not be so.
    pub refused: bool,
    /// Where it stands in what was typed, in bytes, its minus included.
    pub at: Range<usize>,
}

/// What an operator asks of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// `type:` - to be one of these.
    Kind(Vec<DocKind>),
    /// `date:` - to have been changed within this time.
    Changed(Span),
    /// `path:` - to have this in its path, from the beginning of a folder's
    /// or a file's name or of a word in one; lowercased, with `/` between
    /// folders.
    Path(String),
    /// `like:` - to be near this document of the library: its file name, with
    /// the extension or without, or the end of its path; written as
    /// [`By::Path`] is. It puts the documents in order rather than narrowing
    /// them; the words typed beside it do the narrowing.
    Like(String),
}

/// A stretch of time, in seconds since the epoch; open at an end that is not
/// given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Span {
    /// The first second in it.
    pub from: Option<i64>,
    /// The first second after it.
    pub until: Option<i64>,
}

impl Span {
    fn holds(self, second: i64) -> bool {
        self.from.is_none_or(|from| second >= from) && self.until.is_none_or(|until| second < until)
    }
}

impl Question {
    /// Reads a query, its dates by this machine's clock.
    pub fn read(typed: &str) -> Self {
        Self::read_at(typed, &ZonedDateTime::now())
    }

    /// [`Question::read`] with the time it is now given.
    pub fn read_at(typed: &str, now: &ZonedDateTime) -> Self {
        let mut question = Self::default();
        let mut at = 0;
        loop {
            let rest = &typed[at..];
            let start = at + (rest.len() - rest.trim_start().len());
            let mut rest = &typed[start..];
            if rest.is_empty() {
                return question;
            }
            // One minus, and a letter or a quote right after it. Two are a
            // command's flag, one before a digit is a number, and one alone
            // is a dash.
            let refused = rest
                .strip_prefix('-')
                .is_some_and(|after| after.starts_with(|c: char| c.is_alphabetic() || c == '"'));
            if refused {
                rest = &rest[1..];
            }
            let begins = start + usize::from(refused);
            // There is no order by what is least like a document.
            let read = operator(rest, now).filter(|(by, _)| !(refused && matches!(by, By::Like(_))));
            if let Some((by, length)) = read {
                at = begins + length;
                question.operators.push(Operator { by, refused, at: start..at });
                continue;
            }
            let (text, quoted, length) = value(rest);
            at = begins + length;
            question.parts.push(Part {
                text: text.to_string(),
                quoted,
                refused,
            });
        }
    }

    /// The question of what is like a file of the library.
    pub fn like(path: &std::path::Path) -> Self {
        Self {
            parts: Vec::new(),
            operators: vec![Operator {
                by: By::Like(path_key(&path.to_string_lossy())),
                refused: false,
                at: 0..0,
            }],
        }
    }

    /// The words alone, as a model reads them: without the operators, without
    /// what is refused, and without the quotes. Empty when nothing is asked
    /// but what the documents must be.
    pub fn words(&self) -> String {
        let wanted: Vec<&str> = self.parts.iter().filter(|part| !part.refused).map(|part| part.text.as_str()).collect();
        wanted.join(" ")
    }

    /// The documents to find more of, as the `like:` operators name them.
    pub fn likes(&self) -> impl Iterator<Item = &str> {
        self.operators.iter().filter_map(|operator| match &operator.by {
            By::Like(name) => Some(name.as_str()),
            _ => None,
        })
    }

    /// Whether a model has something to read in it: words to find the
    /// meaning of. A document to find more of was read when it was indexed.
    pub fn needs_model(&self) -> bool {
        self.likes().next().is_none() && self.parts.iter().any(|part| !part.refused)
    }

    /// Whether a document is what the operators ask for: `path` as
    /// [`path_key`] gives it, `changed` in seconds since the epoch.
    pub(crate) fn admits(&self, kind: Option<DocKind>, changed: i64, path: &str) -> bool {
        let is = |by: &By| match by {
            By::Kind(kinds) => kind.is_some_and(|kind| kinds.contains(&kind)),
            By::Changed(span) => span.holds(changed),
            By::Path(part) => in_path(path, part),
            By::Like(_) => true,
        };
        if self.operators.iter().any(|operator| operator.refused && is(&operator.by)) {
            return false;
        }
        let same: [fn(&By) -> bool; 3] = [
            |by| matches!(by, By::Kind(_)),
            |by| matches!(by, By::Changed(_)),
            |by| matches!(by, By::Path(_)),
        ];
        same.iter().all(|same| {
            let mut asked = self.operators.iter().filter(|operator| !operator.refused && same(&operator.by)).peekable();
            asked.peek().is_none() || asked.any(|operator| is(&operator.by))
        })
    }
}

/// The day a moment falls on, by this machine's clock, as a `date:` takes it.
pub fn day(second: i64) -> String {
    jiff::Timestamp::from_second(second).map_or_else(|_| String::new(), |at| at.to_zoned_datetime(TimeZone::system()).date().to_string())
}

/// A path as an operator is compared with it: lowercased, `/` between its
/// parts.
pub(crate) fn path_key(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Whether a path has this in it, starting where a name or a word of one
/// starts: `pap` is in `/Papers/lease.pdf` and `ease` is not.
fn in_path(path: &str, part: &str) -> bool {
    path.match_indices(part).any(|(at, _)| {
        let before = path[..at].chars().next_back();
        before.is_none_or(|c| !c.is_alphanumeric()) || !part.starts_with(char::is_alphanumeric)
    })
}

/// Whether a path ends with this, a whole name or several.
pub(crate) fn ends_path(path: &str, name: &str) -> bool {
    path.strip_suffix(name)
        .is_some_and(|before| before.is_empty() || before.ends_with('/') || name.starts_with('/'))
}

/// The word or the phrase something begins with, whether it is in quotes, and
/// how many bytes it takes.
fn value(rest: &str) -> (&str, bool, usize) {
    if let Some((phrase, _)) = rest.strip_prefix('"').and_then(|inside| inside.split_once('"')) {
        return (phrase, true, phrase.len() + 2);
    }
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    (&rest[..end], false, end)
}

/// The operator something begins with, and how many bytes it takes.
fn operator(rest: &str, now: &ZonedDateTime) -> Option<(By, usize)> {
    let (name, after) = rest.split_once(':')?;
    let (value, _, length) = value(after);
    let by = match name.to_ascii_lowercase().as_str() {
        "type" => By::Kind(value.split(',').map(kind).collect::<Option<_>>()?),
        "date" => By::Changed(span(&value.to_lowercase(), now)?),
        "path" => By::Path(Some(path_key(value)).filter(|part| !part.trim().is_empty())?),
        "like" => By::Like(Some(path_key(value)).filter(|name| !name.trim().is_empty())?),
        _ => return None,
    };
    Some((by, name.len() + 1 + length))
}

/// The kind of document a word names: what nooma calls it, what its files end
/// with, and what people call it.
fn kind(word: &str) -> Option<DocKind> {
    Some(match word.to_lowercase().as_str() {
        "markdown" | "md" | "note" => DocKind::Markdown,
        "text" | "txt" => DocKind::Text,
        "pdf" => DocKind::Pdf,
        "docx" | "word" => DocKind::Docx,
        "epub" | "book" => DocKind::Epub,
        "image" | "picture" => DocKind::Image,
        _ => return None,
    })
}

/// The time a `date:` names: a day, a month or a year; `2024..2025`, from the
/// first to the last of them, open where one is left out; `>2025-06` and
/// `<2025-06`, after it and before it.
fn span(value: &str, now: &ZonedDateTime) -> Option<Span> {
    let days = |value: &str| days(value, now.date());
    let (from, until) = if let Some((from, until)) = value.split_once("..") {
        let ends = (
            (!from.is_empty()).then(|| days(from)).map_or(Some(None), |days| days.map(Some))?,
            (!until.is_empty()).then(|| days(until)).map_or(Some(None), |days| days.map(Some))?,
        );
        if ends == (None, None) {
            return None;
        }
        (ends.0.map(|days| days.0), ends.1.map(|days| days.1))
    } else if let Some(after) = value.strip_prefix(">=") {
        (Some(days(after)?.0), None)
    } else if let Some(until) = value.strip_prefix("<=") {
        (None, Some(days(until)?.1))
    } else if let Some(after) = value.strip_prefix('>') {
        (Some(days(after)?.1), None)
    } else if let Some(before) = value.strip_prefix('<') {
        (None, Some(days(before)?.0))
    } else {
        let (from, until) = days(value)?;
        (Some(from), Some(until))
    };
    let second = |date: Option<Date>| midnight(date, now.time_zone());
    Some(Span {
        from: second(from)?,
        until: second(until)?,
    })
}

/// The second a day begins; `None` inside for no day, outside when there is
/// no such second.
fn midnight(date: Option<Date>, zone: &TimeZone) -> Option<Option<i64>> {
    match date {
        Some(date) => Some(Some(date.to_zoned_datetime(zone.clone()).ok()?.timestamp().as_second())),
        None => Some(None),
    }
}

/// The first day of what a word names, and the first day after it. A week is
/// the last seven days with today, a month the last thirty, a year the last
/// three hundred and sixty-five: on a Monday, *this week* would be nothing.
fn days(value: &str, today: Date) -> Option<(Date, Date)> {
    let tomorrow = today.tomorrow().ok()?;
    let last = |days: i64| Some((tomorrow.checked_sub(days.days()).ok()?, tomorrow));
    match value {
        "today" => return last(1),
        "yesterday" => return Some((today.yesterday().ok()?, today)),
        "week" => return last(7),
        "month" => return last(30),
        "year" => return last(365),
        _ => {}
    }
    let mut numbers = value.split('-');
    let year = number(numbers.next()?, 4)?;
    let month = numbers.next().map(|month| number(month, 2)).map_or(Some(None), |n| n.map(Some))?;
    let day = numbers.next().map(|day| number(day, 2)).map_or(Some(None), |n| n.map(Some))?;
    if numbers.next().is_some() {
        return None;
    }
    let narrow = |n: i16| i8::try_from(n).ok();
    let first = Date::new(year, month.map_or(Some(1), narrow)?, day.map_or(Some(1), narrow)?).ok()?;
    let length = match (month, day) {
        (None, _) => 1.year(),
        (Some(_), None) => 1.month(),
        (Some(_), Some(_)) => 1.day(),
    };
    Some((first, first.checked_add(length).ok()?))
}

/// A number of exactly so many digits; `3` for March is as good as `03`.
fn number(digits: &str, length: usize) -> Option<i16> {
    let fits = digits.len() == length || (length == 2 && digits.len() == 1);
    (fits && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Wednesday, in a zone three hours behind.
    fn now() -> ZonedDateTime {
        "2026-12-30T15:00:00-03:00[America/Asuncion]".parse().unwrap()
    }

    fn read(typed: &str) -> Question {
        Question::read_at(typed, &now())
    }

    fn parts(typed: &str) -> Vec<String> {
        read(typed)
            .parts
            .into_iter()
            .map(|part| {
                format!(
                    "{}{}{}",
                    if part.refused { "not " } else { "" },
                    if part.quoted { "exactly " } else { "" },
                    part.text
                )
            })
            .collect()
    }

    /// The days a `date:` covers, the last one included.
    fn dates(value: &str) -> String {
        let question = read(&format!("date:{value}"));
        let [Operator { by: By::Changed(span), .. }] = question.operators.as_slice() else {
            return "words".to_string();
        };
        let day = |second: i64| jiff::Timestamp::from_second(second).unwrap().to_zoned_datetime(now().time_zone().clone());
        let from = span.from.map_or(String::new(), |second| day(second).date().to_string());
        let last = span.until.map_or(String::new(), |second| day(second - 1).date().to_string());
        format!("{from}..{last}")
    }

    #[test]
    fn a_query_is_words_unless_it_says_otherwise() {
        assert_eq!(parts("  warranty  claim "), ["warranty", "claim"]);
        assert_eq!(parts(r#"lease "sixty days" notice"#), ["lease", "exactly sixty days", "notice"]);
        assert_eq!(
            parts(r#"espresso -grinder -"steam wand""#),
            ["espresso", "not grinder", "not exactly steam wand"]
        );
    }

    #[test]
    fn what_looks_like_syntax_is_what_it_says() {
        assert_eq!(parts("Error: no such file"), ["Error:", "no", "such", "file"]);
        assert_eq!(
            parts("std::path::Path don't (a OR b) title:x"),
            ["std::path::Path", "don't", "(a", "OR", "b)", "title:x"]
        );
        assert_eq!(parts(r#"a "quote left open"#), ["a", "\"quote", "left", "open"]);
        // An operator needs a value it knows, right after the colon.
        for typed in ["type: pdf", "type:exe", "date:soon", "date:2026-13", "date:..", "path:", "type:"] {
            assert_eq!(read(typed).operators, [], "{typed}");
            assert_eq!(parts(typed).join(" "), typed);
        }
    }

    #[test]
    fn a_minus_is_not_always_a_refusal() {
        assert_eq!(parts("run --dry-run - at -5 re-read"), ["run", "--dry-run", "-", "at", "-5", "re-read"]);
    }

    #[test]
    fn the_model_reads_the_words_alone() {
        assert_eq!(read(r#"lease "sixty days" type:pdf -grinder -path:Old date:2025"#).words(), "lease sixty days");
        assert_eq!(read("type:pdf -grinder").words(), "");
    }

    #[test]
    fn an_operator_says_where_it_stands() {
        let typed = r#"счёт -type:pdf  path:"Old papers" x"#;
        let question = read(typed);
        let texts: Vec<&str> = question.operators.iter().map(|operator| &typed[operator.at.clone()]).collect();
        assert_eq!(texts, ["-type:pdf", r#"path:"Old papers""#]);
        assert!(question.operators[0].refused);
        assert_eq!(question.operators[1].by, By::Path("old papers".to_string()));
        assert_eq!(parts(typed), ["счёт", "x"]);
    }

    #[test]
    fn a_date_is_a_day_a_month_a_year_or_a_stretch() {
        assert_eq!(dates("2026-03-09"), "2026-03-09..2026-03-09");
        assert_eq!(dates("2026-2"), "2026-02-01..2026-02-28");
        assert_eq!(dates("2025"), "2025-01-01..2025-12-31");
        assert_eq!(dates("today"), "2026-12-30..2026-12-30");
        assert_eq!(dates("yesterday"), "2026-12-29..2026-12-29");
        assert_eq!(dates("Week"), "2026-12-24..2026-12-30");
        assert_eq!(dates("month"), "2026-12-01..2026-12-30");
        assert_eq!(dates("2024..2025"), "2024-01-01..2025-12-31");
        assert_eq!(dates("2025-06.."), "2025-06-01..");
        assert_eq!(dates("..2025-06"), "..2025-06-30");
        assert_eq!(dates(">2025-06"), "2025-07-01..");
        assert_eq!(dates(">=2025-06"), "2025-06-01..");
        assert_eq!(dates("<2025-06"), "..2025-05-31");
        assert_eq!(dates("<=2025-06"), "..2025-06-30");
        for not in ["2025..soon", "2026-02-30", "26", "2026-1-1-1", ">", "2026-+1"] {
            assert_eq!(dates(not), "words", "{not}");
        }
    }

    #[test]
    fn two_of_a_kind_are_either_and_two_kinds_are_both() {
        let papers = "c:/users/someone/papers/lease-2025.pdf";
        let march = 1_772_323_200; // 2026-03-01
        let admits = |typed: &str| read(typed).admits(Some(DocKind::Pdf), march, papers);
        assert!(admits("lease"));
        assert!(admits("type:pdf"));
        assert!(admits("type:docx type:pdf") && admits("type:docx,pdf"));
        assert!(!admits("type:docx"));
        assert!(admits("type:pdf date:2026 path:papers"));
        assert!(!admits("type:pdf date:2025"));
        assert!(!admits("-type:pdf") && !admits("type:pdf -path:papers"));
        assert!(admits("-type:docx -date:2025"));
    }

    #[test]
    fn a_path_is_met_at_the_beginning_of_a_word() {
        let path = path_key(r"C:\Users\Someone\Papers\Old Lease_2025.pdf");
        for part in [
            "Papers",
            "pap",
            "papers/old",
            r"Someone\Papers",
            "lease",
            "2025",
            "/papers/",
            "C:/Users",
            ".pdf",
        ] {
            assert!(in_path(&path, &path_key(part)), "{part}");
        }
        for part in ["apers", "ease", "papers/lease"] {
            assert!(!in_path(&path, &path_key(part)), "{part}");
        }
    }

    #[test]
    fn a_document_to_find_more_of_is_named_and_needs_no_model() {
        let question = read(r#"like:Lease.PDF like:"Old papers/The deed" type:md rent"#);
        assert_eq!(question.likes().collect::<Vec<_>>(), ["lease.pdf", "old papers/the deed"]);
        assert_eq!(question.words(), "rent");
        assert!(!question.needs_model() && read("rent").needs_model());
        assert!(!read("type:md -rent").needs_model(), "nothing to read the meaning of");
        assert!(question.admits(Some(DocKind::Markdown), 0, "/any.md"), "it narrows nothing by itself");
        assert_eq!(parts("-like:lease.pdf like:"), ["not like:lease.pdf", "like:"], "words, both of them");
        assert!(ends_path("c:/old papers/the deed.md", "the deed.md") && !ends_path("c:/old papers/the deed.md", "deed.md"));
    }
}
