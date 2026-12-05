# ADR 0015: Copies of one text are one row, and the meaning has no floor

- Status: accepted
- Date: 2026-12-05

## Context

Two things made an answer worse than the index behind it.

A library holds the same text in several files: a note copied into another
folder, a draft saved again under a new name, the PDF printed from a note,
one document copied between projects with their names changed in it. Each
answers a search as well as the next, so the list showed the same text two,
three, four times, and pushed the other answers off its first ten.

And the half by meaning always answers. Asked `zzzqqq`, the demo library of
ten notes answered with all ten, each at a cosine of about 0.78; the window's
"Nothing found" was out of reach as long as the meaning had a model. The plan
asked for a floor - a cosine per model in the catalogue, or a cut of what
falls far below the first - chosen by measurement, without losing the
answers that cross languages, which come with lower cosines.

## Decision

### Copies

**A print per document, by its text.** Every document is given a print when
it is read: its words - letters and digits, lowercased, `ё` as `е`, without
the markup - cut into overlapping runs of three, and of those runs a MinHash
sketch: 128 hash functions, each keeping the least hash any run gives under
it, of which the low 16 bits are stored. 256 bytes, the same for a note of a
line and a book. The share of slots on which two prints agree estimates the
share of runs the texts have in common (Jaccard), give or take 0.03 near the
line. A chunk's heading is read where it starts its text, as the PDF printed
from the note prints it; the title is left out, since copies are renamed and
notes made from one template are named apart. A document with no words has
no print and is nobody's copy.

Why the text and not the bytes: a PDF printed from a note shares no byte
with it, and a copy with a name changed has another hash. Why runs of three
and not words: two notes on one subject share most of their words and few
runs, while a copy keeps nearly all of its runs. Why a sketch and not the
runs themselves: one size per document, and a comparison of two of them is
128 integers, cheap enough to make between every pair of a list.

**Stored on every chunk of the document**, as a bytes field of the full-text
index (format 8). A hit is read from its chunk, so the print comes with it
and nothing else is looked up. 256 bytes a chunk - 4.7 MB over the 18,579
chunks of the private archive.

**Folded in the one list.** `hybrid::fuse` - the one road for `find`,
`similar`, `eval` and the window - ranks as before, then reads the ranked
list from the top: a document whose print is a copy of a row's already taken
joins that row as a copy instead of making its own. The row is shown by the
copy ranked first and names the others (`Ranked::copies`: path, kind, title,
line, page, modified, and likeness). The whole list is read before it is cut,
so a copy ranked past the limit is still named. Copies do not add up: three
copies of a note rank as the note does. `eval` counts a row as answering when
any of its places is expected.

**The line is 0.85**, measured. On the private archive - 1,293 documents with
a print, every one of their 835,278 pairs - 16 pairs read 1.00 (copies), six
read 0.94-0.98 (one decision record copied between projects, the projects'
names changed in it), and the next highest is 0.82 (two variants of one set
of drawings), followed by a version of that record with a paragraph added
(0.80) and project notes made from one template of twenty words (up to
0.80). Made for the purpose, from the PDF fixture's text: the note and the
PDF printed from it 0.96, the note and a version grown by a section of a
third 0.83, the note with one paragraph of five rewritten 0.67. Nothing in
the archive fell between 0.82 and 0.94, and the line is in that gap, nearer
its bottom than its top. High on purpose: a row that hides a document which
is not the same text - a variant, a later version - costs the person more
than a row too many.

Measured against the query sets, folding moved no answer: on the private
archive hit@10 of the one list is 0.614 and MRR 0.427 before and after; on
the synthetic set hit@10 1.00 and MRR 0.755 before and after.

### The floor of meaning

**There is no floor.** It was measured on both query sets (70 questions on
the private archive of 1,299 documents, 32 on the synthetic set of 24), and
on 25 queries no document answers - 15 of keyboard nonsense and made-up
words, 10 on subjects neither library holds. Every signal the meaning has
was tried, and none separates nonsense from an answer:

- **A cosine per model.** The nearest document to nonsense is at 0.78-0.82
  in the synthetic set and 0.83-0.87 in the archive; answers within the
  first ten start at 0.80 and their median is 0.865. The nearest of more
  documents is nearer, so a fixed line is wrong for some library whatever it
  is.
- **The cosine against the library's own spread** for the question - its
  mean, median, 99th percentile, standard score. An answer stands as little
  as 1.3 standard deviations above the mean (0.03 above the median), while
  the nearest of 1,299 documents to nonsense stands 3.9 above (0.06 above
  the median): about what the nearest of that many unrelated texts does.
- **A cut far below the first.** Answers in the first ten lie at most 0.053
  below the first (synthetic, across languages) and 0.025 (archive) - and
  the first ten nearest to nonsense lie within 0.04 of each other. A cut
  keeps the nonsense and risks the answers across languages.
- **How nonsense the question itself reads to the model**: its cosine with
  the mean of fifty nonsense queries, without the language. Held-out
  nonsense reads 0.86-0.93; whole questions up to 0.90; but one- and
  two-word questions read up to 0.93 - *Salary*, *visit* as near as
  `zzzqqq`.
- **How the model's tokenizer splits the question**: the share of its words
  read in at most two pieces. Nonsense mostly reads 0; but *Groceries*,
  *embassy*, *deploy* do too.
- **The last two only where the words found nothing.** No question with an
  answer in either set found nothing by its words, so on the sets this costs
  nothing - but a short question in the other language than the library's
  finds nothing by its words in a library of one language, and it is
  exactly the question these signals mistake for nonsense. The answers
  across languages are what the meaning is for (ADR 0008).

**Said, not hidden.** When no row of the list holds a word of the question,
the list is headed `none of these has the query's words - only the nearest in
meaning` (in the window: beside the count; in `find`: above the list), and
every row keeps its cosine. A person who typed nonsense sees why the rows are there; a
person who asked across languages keeps the answer.

## Consequences

- The full-text format is 8: the index is rebuilt once, from the files. The
  vectors are untouched - they are keyed by the text of a passage, and the
  passages did not change.
- `Hit` carries its document's print (`Hit::print`, not serialized) and
  `Ranked` its copies (`Ranked::copies`, in `find --json` as `copies`, an
  array on every hit). Both are new public fields of `nooma_core` types.
- A copy is told by text: two files of the same text and different meaning
  to their owner - a template filled in identically twice - are one row.
  The row names every place.
- With the model, "Nothing found" stays out of reach of a library that has
  documents with vectors: the meaning's nearest are always shown, and said
  to be only that. A model that separates nonsense from an answer by its
  cosine would change this; the measurement is the one to repeat when the
  model changes (the queries no document answers are kept with the bench).
