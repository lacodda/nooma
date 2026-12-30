# ADR 0016: A name is indexed whole, and the query is read by nooma

- Status: accepted
- Date: 2026-12-29

## Context

The half by words is there to be exact: the invoice by its number, the error
by its code. The analyzer cuts a text at everything that is not a letter or a
digit, which is right for prose and wrong for a name. `APP_MAX_BATCH_DAYS`
became *app*, *max*, *batch* and *day*; the address of a network card became
six scraps of two characters. Typed alone, a name still found its document,
as a phrase of its pieces. Typed the way people type it, with a few words
around it that the document does not use - "what does APP_MAX_BATCH_DAYS do" -
no document held every word, the search fell back to any of them, and the
one that says the name went under those that hold its pieces, or the other
words. In the fused list it lost again: a chunk's place is weighed by the
square of the share of the question it holds, and it held the name and
nothing else.

The query sets did not show it. The real one has twelve questions with an
identifier, some of whose answers do not contain it.

Beside it was a second fault. The query was read by the search library's own
grammar, where a colon names a field, an apostrophe opens a quote and a
bracket a group. The index has no field called `Error`, so *Error: no such
file* lost a word, and `std::path::Path` found nothing at all.

## Decision

**A name is a shape.** Letters and digits held together by `_ - : . / \ @ +`,
a code that mixes letters with digits, a number of five digits and more; a
path gives its steps too. What only looks like one is left out: words joined
by hyphens (*read-only*, *10-minute*), *e.g.*, *w/o*, a time, a fraction. No
list, no languages, one function for a chunk and for a query (`names.rs`).

**Each chunk is indexed by its names beside its words**, lowercased and
otherwise as written, in a field of their own. The names of the title, the
headings, tags and links count as the chunk's.

**A name found is worth its rarity, six times.** BM25 gives a word that keeps
returning 2.2 times its rarity, and nooma counts a title three times: six is
as much as the rarest word could earn there. From five up the answers do not
change; at three one name in twenty slips from the first place.

**A chunk that holds the names holds the question.** Its share is the share of
the words, and of what is missing, the rarity of the names it holds over the
rarity of all that were asked - or over that of the rarest name there can be,
whichever is more, so a name half the library holds says little even alone.

**A code is found by its beginning** when nothing holds it whole: seven
characters and more, with a digit in them, and at most eight names beginning
so. That is how a commit and a key's fingerprint are typed.

**nooma reads the query itself** (`question.rs`): a phrase in quotes, a word
refused by a minus, `type:`, `date:` and `path:` with a value they know, and
words. Everything else is what it says. The question is read once, for both
halves: the model reads its words without the syntax, and what narrows the
documents narrows them for the meaning too - when few are left, their vectors
are compared one by one, since the graph leads to the closest of all. A
refused word keeps out the document that says it, not the chunk.

## Measured

On a frozen copy of the private archive: 1,299 documents, 19,832 chunks. The
new set is 210 names of seven kinds that one document alone holds, one in
five typed alone and four in a short question, in Russian or English, whose
other words the document need not have.

| | Before | After |
| --- | --- | --- |
| Names, words alone: MRR | 0.20 | **0.98** |
| Names, one list: MRR | 0.36 | **0.99** |
| - the answer first | 0.31 | **0.98** |
| - among the first ten | 0.49 | **1.00** |
| Private archive, 70 questions, one list: MRR | 0.446 | 0.447 |
| - among the first ten | 0.61 | 0.63 |
| Synthetic set, 32 questions, one list: MRR | 0.755 | 0.755 |

The index grows by a twentieth, from 23.6 MB to 24.8.

Tried and left out:

- *Counting hyphenated words as names.* Each is rare, so each looked telling:
  *non-commercial* in a question lifted two documents over the answer, and
  the private archive lost 0.017 of its MRR.
- *Weighing every word by its rarity in the share*, and not the names alone.
  No better on the archive, and the synthetic set lost 0.036.

## Consequences

- The index format is 9: the library is built again at the first update,
  about half a minute for a thousand documents. The vectors stay.
- The search library's syntax that happened to work - `title:word`, `AND`,
  ranges, wildcards - is text now. None of it was documented.
- What a file is, where, and when it was changed are fast fields, so a search
  is narrowed, and the files changed last are listed, without reading a chunk.
