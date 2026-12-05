//! The same text in more than one place.
//!
//! A note copied into another folder, a draft saved again under a new name,
//! a PDF made from a note, a book's chapter kept beside the book: one text,
//! several files. Each of them answers a search as well as the next, so a
//! search that tells them apart only by path answers with the same text
//! three times, and everything else moves down the list by two. Copies are
//! one row of the answer, naming the other places.
//!
//! # A print
//!
//! Whether two files are copies is a question about their text, not their
//! bytes: a PDF made from a note shares no byte with it, and a copy with one
//! sentence changed has another hash. So each document is given a print when
//! it is read - a sketch of the runs of words it holds - and two documents
//! are copies when their prints say most of their runs are the same.
//!
//! The text is read as words - letters and digits, lowercased, `ё` as `е` -
//! and cut into overlapping runs of three. Two texts are as alike as the
//! share of their runs they have in common. Runs, not words: two notes on
//! one subject share most of their words and few runs of three, and a copy
//! with a name changed keeps all of its runs but a handful.
//!
//! The share is estimated rather than counted, so a print is small and of
//! one size whatever the length of the text: each of 128 hash functions
//! keeps the smallest hash any run gives under it (MinHash), and the share of
//! the 128 on which two prints agree estimates the share of runs the texts
//! have in common, give or take three hundredths near the line. Of each
//! smallest hash the low 16 bits are kept - two prints agree by chance on one
//! in 65 536 - so a print is 256 bytes.
//!
//! # What a print reads
//!
//! The text the index holds, in order: each chunk's words, after the heading
//! it starts under when that heading is new. That is the text of the note
//! as it reads, without the markup around it - which is what a PDF made from
//! the note holds too. The title is left out: a copy is often renamed, and
//! notes made from one template are named apart and say the same.

use crate::document::Document;

/// Hash functions in a print.
pub const HASHES: usize = 128;

/// Words in a run.
const RUN: usize = 3;

/// The share of runs two documents hold in common, from which on they are
/// copies of one text.
///
/// Measured on a real library and on copies made for the purpose. Above it:
/// copies, a note and the PDF printed from it (0.96), one document copied
/// between projects with their names changed in it (0.94-0.98). Below it: a
/// note and the version of it grown by a section (0.83), two variants of one
/// set of drawings (0.82), notes made from one template (up to 0.80), a note
/// with one paragraph of five rewritten (0.67). A row hiding a document that
/// is not the same text costs more than a row too many, so the line is high.
/// See `docs/adr/0015-copies-and-the-floor-of-meaning.md`.
pub const COPY: f32 = 0.85;

/// A sketch of the runs of words a document holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Print([u16; HASHES]);

impl Print {
    /// The print of a document's text; `None` for a document with no words
    /// in it - a scan read by its name - which is a copy of nothing.
    pub fn of(document: &Document) -> Option<Self> {
        let mut words: Vec<String> = Vec::new();
        let mut heading: Option<&String> = None;
        for chunk in &document.chunks {
            let under = chunk.headings.last();
            if under.is_some() && under != heading {
                push_words(under.into_iter().map(String::as_str), &mut words);
            }
            heading = under;
            push_words(std::iter::once(chunk.text.as_str()), &mut words);
        }
        Self::of_words(&words)
    }

    /// The print of one text, as a document holding only it would have.
    #[cfg(test)]
    pub(crate) fn of_text(text: &str) -> Option<Self> {
        let mut words = Vec::new();
        push_words(std::iter::once(text), &mut words);
        Self::of_words(&words)
    }

    /// The print of text read as words; `None` when there are none.
    fn of_words(words: &[String]) -> Option<Self> {
        if words.is_empty() {
            return None;
        }
        let mut least = [u64::MAX; HASHES];
        // A text shorter than a run is one run.
        for run in words.windows(RUN.min(words.len())) {
            let hash = run_hash(run);
            for (slot, seed) in least.iter_mut().zip(SEEDS.iter()) {
                *slot = (*slot).min(mix(hash ^ seed));
            }
        }
        // The low bits of each: as evenly spread as the whole hash.
        Some(Self(least.map(|hash| hash as u16)))
    }

    /// The share of runs of words the two documents hold in common, as the
    /// prints estimate it: one for the same text, near zero for two texts
    /// that only share their subject.
    pub fn likeness(&self, other: &Self) -> f32 {
        let same = self.0.iter().zip(&other.0).filter(|(a, b)| a == b).count();
        same as f32 / HASHES as f32
    }

    /// Whether the two documents are copies of one text.
    pub fn is_copy_of(&self, other: &Self) -> bool {
        self.likeness(other) >= COPY
    }

    /// The print as the index stores it.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|slot| slot.to_le_bytes()).collect()
    }

    /// A print as the index stored it; `None` for bytes of another length.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (pairs, rest) = bytes.as_chunks::<2>();
        if pairs.len() != HASHES || !rest.is_empty() {
            return None;
        }
        let mut slots = [0u16; HASHES];
        for (slot, pair) in slots.iter_mut().zip(pairs) {
            *slot = u16::from_le_bytes(*pair);
        }
        Some(Self(slots))
    }
}

/// The words of some texts, lowercased, `ё` as `е`, appended in order.
fn push_words<'a>(texts: impl Iterator<Item = &'a str>, words: &mut Vec<String>) {
    for text in texts {
        for word in text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
            words.push(word.to_lowercase().replace('ё', "е"));
        }
    }
}

/// A run of words as one 64-bit hash: FNV-1a over the words with a byte no
/// word holds between them, so `ab c` and `a bc` differ. Written out rather
/// than taken from the standard library, whose hasher may change from one
/// Rust to the next: a print is stored, and has to mean the same when read.
fn run_hash(run: &[String]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for word in run {
        for byte in word.bytes().chain(std::iter::once(0xff)) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// The finishing step of MurmurHash3: every bit of the input moves every bit
/// of the output, so one hash xored with different seeds gives unrelated
/// values - a family of hash functions out of one.
fn mix(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

/// One seed per hash function, from SplitMix64 started at a fixed value:
/// the same on every machine, and stored prints depend on it.
const SEEDS: [u64; HASHES] = {
    let mut seeds = [0u64; HASHES];
    let mut state: u64 = 0x6e6f_6f6d_6120_7072; // "nooma pr"
    let mut i = 0;
    while i < HASHES {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        seeds[i] = z ^ (z >> 31);
        i += 1;
    }
    seeds
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Chunk, Document};

    fn note(chunks: &[(&[&str], &str)]) -> Document {
        Document {
            title: "note".to_string(),
            aliases: Vec::new(),
            tags: Vec::new(),
            links: Vec::new(),
            chunks: chunks
                .iter()
                .enumerate()
                .map(|(i, (headings, text))| Chunk {
                    headings: headings.iter().map(|h| h.to_string()).collect(),
                    text: text.to_string(),
                    line: i as u32 + 1,
                    page: None,
                    recognized: false,
                })
                .collect(),
        }
    }

    fn print(text: &str) -> Print {
        Print::of(&note(&[(&[], text)])).unwrap()
    }

    const LEASE: &str = "The lease of the warehouse on Dock Street runs for three years from the first of March. \
        Rent is paid quarterly in advance, and the tenant keeps the loading bay clear at all times. \
        Either side may end the lease with six months of notice in writing, sent to the address above. \
        Repairs to the roof are the landlord's; repairs to the doors and the floor are the tenant's. \
        The deposit is returned within thirty days of the keys, less what the floor and the doors cost.";

    #[test]
    fn the_same_text_is_a_copy_whatever_its_markup_and_case() {
        let copy = LEASE.to_uppercase().replace(". ", ".\n\n- ");
        assert_eq!(print(LEASE).likeness(&print(&copy)), 1.0);
        assert!(print(LEASE).is_copy_of(&print(&copy)));
    }

    /// The lease kept for another warehouse, its street renamed: a copy,
    /// and said to be not quite the same.
    #[test]
    fn a_copy_with_a_name_changed_is_still_a_copy() {
        let renamed = LEASE.replace("Dock Street", "Mill Lane");
        let likeness = print(LEASE).likeness(&print(&renamed));
        assert!((COPY..1.0).contains(&likeness), "{likeness}");
    }

    /// A sentence of five rewritten is a new version, not a copy: a row of
    /// its own, since it may be the one searched for.
    #[test]
    fn a_sentence_rewritten_makes_another_text() {
        let edited = LEASE.replace(
            "Rent is paid quarterly in advance, and the tenant keeps the loading bay clear at all times.",
            "Rent is paid every month, on the first working day.",
        );
        let likeness = print(LEASE).likeness(&print(&edited));
        assert!((0.5..COPY).contains(&likeness), "{likeness}");
    }

    #[test]
    fn two_notes_on_one_subject_are_not_copies() {
        let other = "Our warehouse lease ends in March; the landlord wants a quarterly rent and a deposit, \
            and asks who repairs the roof and the loading doors if the tenant leaves early.";
        let likeness = print(LEASE).likeness(&print(other));
        assert!(likeness < 0.2, "{likeness}");
    }

    /// The heading a note's chunk starts under is read once, as the PDF made
    /// from the note prints it once - above the text it heads.
    #[test]
    fn a_heading_is_read_where_it_starts_its_text() {
        let markdown = note(&[(&["Lease"], "The lease runs for three years."), (&["Lease"], "Rent is paid quarterly.")]);
        let printed = note(&[(&[], "Lease\n\nThe lease runs for three years. Rent is paid quarterly.")]);
        assert_eq!(Print::of(&markdown).unwrap().likeness(&Print::of(&printed).unwrap()), 1.0);
    }

    #[test]
    fn a_document_without_words_has_no_print_and_a_short_one_has_one() {
        assert!(Print::of(&note(&[(&[], " · — ")])).is_none());
        assert!(Print::of(&note(&[])).is_none());
        assert_eq!(print("Ёлка").likeness(&print("елка")), 1.0);
        assert!(print("ёлка").likeness(&print("палка")) < 0.1);
    }

    #[test]
    fn a_print_reads_back_as_it_was_stored() {
        let print = print(LEASE);
        assert_eq!(Print::from_bytes(&print.to_bytes()), Some(print.clone()));
        assert_eq!(print.to_bytes().len(), 2 * HASHES);
        assert_eq!(Print::from_bytes(&[1, 2, 3]), None);
    }

    /// The hash functions are fixed: a print stored by one build is read by
    /// the next. A change to them is a change to the index format.
    #[test]
    fn the_hash_functions_do_not_move() {
        assert_eq!(&print("one two three four").to_bytes()[..8], &[128, 174, 68, 179, 28, 39, 121, 81]);
    }
}
