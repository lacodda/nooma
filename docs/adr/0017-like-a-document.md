# ADR 0017: Near a document is near the middle of what it says

- Status: accepted
- Date: 2026-12-29

## Context

`nooma similar` took a file for a passage: its text was handed to the model,
which reads the first 512 tokens of it, about a page. For a paragraph that is
all there is. For a report of thirty pages it is the introduction, and the
documents found were near the introduction.

The vectors of the whole document are in the index already - it was read when
it was indexed. What was not decided is how to compare a document of forty
passages with another of three.

## Decision

**A document of the library is looked for as one vector: the middle of the
vectors of its passages.** What is found is the passage of each other document
nearest to it, as for any other search, so a row still opens at the place that
answers. No model is loaded. It is asked for in the query, `like:lease.pdf`,
so it is narrowed by `type:`, `date:`, `path:` and by words, and kept as a
saved search, like any other; `nooma similar <FILE>` does the same for a file
of the library.

Beside `like:` the words narrow and do not rank: every one must occur.

A row says whether a link already stands between the two documents. The rest
are related by what they say and nothing else, and those are the ones worth
being told of.

## Measured

Two documents a person has linked are related, and nobody chose the links for
this test. In the private archive (1,299 documents, 19,832 passages) 215 notes
were taken that link, or are linked from, one to fifteen others, and each rule
was asked for ten documents near each. The links themselves are in the text
the model reads, for every rule alike.

| Rule | MRR | A linked one in the first ten | Of all linked, in the first ten |
| --- | --- | --- | --- |
| The first passage, as it was | 0.543 | 0.68 | 0.54 |
| The middle against the middle | 0.491 | 0.69 | 0.54 |
| **The middle against each passage** | **0.567** | **0.73** | **0.60** |
| The closest pair of passages | 0.538 | 0.71 | 0.58 |
| Each passage's closest, averaged | 0.556 | 0.73 | 0.61 |
| The same, of the best quarter of them | 0.560 | 0.75 | 0.62 |
| The same, both ways | 0.553 | 0.73 | 0.62 |

The averaged rules are within a hundredth or two of the chosen one, below it
at the first place and above it at the tenth, and cost a search for every
passage of the document instead of one. On 215 questions that is no
difference to pay for.

## Consequences

- A document whose vectors are not computed yet is not like anything: the
  answer says how many are behind.
- A long document on two subjects is looked for between them. Its parts are
  passages to paste.
- The files that link to a document are stored on its first passage.
