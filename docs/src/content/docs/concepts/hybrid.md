---
title: One list from two halves
description: How the words and the meaning are ranked together, why a word in common counts for little, what freshness adds, and how the balance was measured.
---

nooma searches two ways. The words find a document because the words of the question occur in it: the invoice by its number, the error by its code, the note by the name you remember. The [meaning](/nooma/concepts/meaning/) finds it because it is about the same thing, in whatever words: the note you wrote about the kettle when you ask about limescale. Each fails where the other works, so neither alone is the product. Since v0.8.0, `find` and the window ask both and show one list - one row per document, best first, each row saying which half found it.

## By rank, not by score

A full-text score and a cosine are not on one scale. The first grows with the length of the question and the rarity of its words; the second sits in a narrow band that differs from model to model. Adding them would let whichever happened to run larger decide. What both halves agree on is order, so a document earns from each half that found it a share that falls with its place in that half's list - reciprocal rank fusion - and the list is ordered by the sum. A document both halves put near the top is the strongest answer there is; a document only one half found still gets its place.

Each half is asked for thirty documents at the least, more than are shown: a document the words put twentieth and the meaning third belongs near the top, and is only found when both lists reach that far.

## A word in common is not an answer

When no document holds every word of the question, the words take the documents holding some of them, and the list says so. For a question asked in words the answer does not use, those are the documents that share a word with it and nothing else - a tower crane for a dripping tap, *кран* both. Ranked like the rest, they push the document the meaning found down and out of sight.

So what the words add for a document is weighed by how much of the question its chunk holds, squared: all of it counts fully, half of it a quarter. Less than half moves nothing the meaning has put in order - since v0.19.0 such a document keeps the place the meaning gave it, and one the words alone found so comes after all of those. A chunk that holds the whole question - a code, a name, a phrase - still leads what the meaning merely put first.

Words that most of the library holds - *the*, *for*, *и* - are left out of both the weaker search and the count: on their own they match nearly every document, and holding them says nothing. Which words those are, the library counts for itself, a word at a time; there is no list of stop words per language to keep.

## A name is one word

`APP_MAX_BATCH_DAYS`, `e4:5f:01:00:9c:be`, `src/pages/main.ts`, an order's number: cut into words the way prose is, a name is a handful of scraps that any page may hold. So since v0.19.0 each is indexed whole beside its words, and a chunk that says the name you typed comes first, whatever else is in the question - *what does APP_MAX_BATCH_DAYS do* finds the page that lists the setting, not the ones about batches and days. What finding a name is worth is its rarity: one that a single note holds decides the answer, `readme.md` hardly moves it.

A name is told by its shape, not by a list: letters and digits joined by `_ - : . / \ @ +`, a code that mixes the two, a number of five digits and more. Words joined by a hyphen - *read-only* - are words. A code that nothing holds whole is looked for by its beginning, from seven characters: the short form of a commit, the first pairs of a key's fingerprint.

On 210 names that one document of the private archive holds, most of them typed inside a short question, the answer comes first for 98 in a hundred; before, for 31. The rest is in [ADR 0016](https://github.com/lacodda/nooma/blob/main/docs/adr/0016-names-whole.md).

## Near a whole document

`like:lease.pdf` looks for what is near a document of the library, and a document is many passages. Since v0.19.0 it is looked for by the middle of them: one vector, made of the ones the index already holds, so no model is needed and a report of thirty pages is not judged by its introduction. The passage nearest to that in every other document is its place in the list, and where its row opens.

Which rule finds related documents best was measured on links: 215 notes of the private archive that link to, or are linked from, a few others. By its first page a note had a linked one among the first ten in 68 cases of a hundred; by its middle, in 73. Comparing two documents passage by passage found one or two more in a hundred at best, for a search per passage. The table is in [ADR 0017](https://github.com/lacodda/nooma/blob/main/docs/adr/0017-like-a-document.md).

## Fresh, a little

A note edited this week is a little more likely to be the one you mean than one untouched for a year. A recently modified document gets up to a tenth more, and the bonus halves every thirty days. A little is the point: freshness settles a near tie between two documents that answer about as well, and does not lift a weak answer over a good one. A clock set wrong, stamping a file in the future, counts as now and no more.

## What a row shows

The chunk shown for a document is the one from the half that carried it: the words' chunk with the matching words marked, when the words carried it; the meaning's chunk from the sentence that answered, marked, when the meaning did - see [Why a row was found](/nooma/concepts/languages/#why-a-row-was-found). The row says which halves found it - the window with a badge for each, `find` in brackets after the title: `words`, `some words` when no document held them all, `meaning 0.84` with the cosine, or both - and `another language` when the meaning found it across languages.

The score of a row is the sum, freshness included. It orders one list; it is not comparable between two searches, and the window draws it as a bar against the first row rather than as a number.

## One text, one row

A note copied into another folder, a draft saved again under a new name, a PDF printed from a note, a chapter kept beside its book: one text in several files. Each answers a search as well as the next, so a list that tells them apart only by path shows the same text three times - and the two answers it pushed off the first ten are the ones you were looking for. Since v0.18.0, copies of one text are one row. The copy ranked first shows it, and the row names the others: the window with a badge - `3 places` - and the places under the path in the preview, each opening where its text is; `find` with a line `also in <place>` for each; `--json` with `copies`. Copies do not add up: three copies of a note rank as the note does, not three times as high.

Whether two files are copies is a question about their text, not their bytes. A PDF printed from a note shares no byte with it, and a copy with a sentence changed has another hash. So every document is given a **print** when it is read: its words - lowercased, `ё` as `е`, without the markup - cut into overlapping runs of three, and of those runs a sketch of 256 bytes (MinHash: 128 hash functions, each keeping the least hash any run gives under it). Two prints estimate the share of runs their texts have in common, and documents sharing at least 85% of them are copies. Runs of three rather than words: two notes on one subject share most of their words and few runs, while a copy with a name changed in it keeps nearly all of them. A document with no words - a scan with no OCR to read it - is nobody's copy. The title is left out: copies are often renamed, and notes made from one template are named apart and say the same.

The line is high on purpose: a row that hides a document which is not the same text costs a search more than one row too many. Measured on the private archive below - 1,293 documents, every one of their 835,278 pairs - and on copies made for the purpose:

| Two documents | Share of runs in common |
| --- | --- |
| A note and its copy | 1.00 |
| A note and the PDF printed from it | 0.96 |
| One document copied between projects, their names changed in it | 0.94-0.98 |
| A note and the version of it grown by a section | 0.83 |
| Two variants of one set of drawings | 0.82 |
| Notes made from one template, twenty words each | up to 0.80 |
| A note with one paragraph of five rewritten | 0.67 |

The first three are one row, the rest are rows of their own. In the archive nothing fell between 0.82 and 0.94, and the line is in that gap.

## Nearest is not found

The meaning always has a nearest document, and in a small library it has all of them. Asked `zzzqqq`, a library of ten notes answers with ten, each at a cosine of about 0.78: the model puts every text within a narrow band of every other, nonsense included. A threshold would be the obvious cure, and v0.18.0 measured whether one exists, on both query sets and on queries no document answers - keyboard nonsense, made-up words, and questions on subjects neither library holds. None does:

- **A cosine.** Nonsense reaches 0.82 in the 24 documents of the synthetic set and 0.87 in the 1,299 of the private archive, while answers start at 0.80 and their median is 0.865: the nearest of more documents is nearer, so any fixed line is wrong for some library.
- **The cosine against the library's own spread.** An answer can stand only 1.3 standard deviations above the library's mean for its question, where the nearest of 1,299 documents to nonsense stands 3.9 above - about what the nearest of that many unrelated texts does.
- **How nonsense the question itself reads to the model.** Keyboard mash sits close to one direction of the model's space, but so do real one-word questions: *Salary* and *visit* read as near to it as `zzzqqq`.
- **How the model's tokenizer splits the question.** Nonsense falls into short pieces, but so do *Groceries* and *embassy*.

Each line that kept nonsense out would also drop answers - first those to short questions asked in the other language than the library's, which is what the meaning is there for. So nooma does not hide what the meaning found. It says what it is: when no row holds a word of the question, the list is headed `none of these has the query's words - only the nearest in meaning`, and each row keeps its cosine.

## No dial

The balance between the words and the meaning is not a setting. A dial would hand the measurement to the person searching, who would have to find out by trying what the query sets below already say. The numbers - how fast a place stops counting, how much the words weigh against the meaning, how much a share of the question counts, how much freshness adds - were measured, and changing any of them is measured the same way.

## How it was measured

With [`nooma eval`](/nooma/reference/eval/), on the two query sets that chose the model. First the halves' answers to every question were taken down, thirty documents each; then every way of ranking them together was scored against the known answers: reciprocal rank fusion with the place it stops counting from 1 to 60, the words weighed from three quarters to twice the meaning, the share of the question counted plainly, squared and cubed, and a weighted sum of scores normalized per search beside it. The settings that scored best form a broad flat region - every neighbour of the chosen point within a couple of hundredths - and nooma uses its middle rather than its single best point, which on seventy questions would be fitting noise.

MRR - the mean of one over the rank of the answer - as v0.9.0 measures, with the meaning compared [without the language](/nooma/concepts/languages/):

| | Words | Meaning | One list |
| --- | --- | --- | --- |
| Private archive, all 70 questions | 0.27 | 0.40 | **0.45** |
| - Russian about Russian (25) | 0.49 | 0.45 | **0.57** |
| - English about English (8) | 0.21 | 0.75 | **0.77** |
| - carrying an identifier (12) | 0.38 | 0.54 | **0.62** |
| - across languages (25) | 0.01 | **0.18** | 0.15 |
| Synthetic set, 32 questions | 0.48 | **0.86** | 0.76 |

The private archive is the author's own: 1,001 notes and documentation pages, 13,767 chunks, mostly Russian with English throughout, and questions written the way someone half-remembering a note types them. Nothing of it is in the repository; only these numbers are. On it the one list answers better than either half in every group within a language, and puts the answer first a quarter more often than the meaning alone (hit@1 0.34 against 0.27). Across languages it trails the meaning a little: the words find only decoys there, in the question's language, and a decoy found by both halves stands above the answer.

The synthetic set in the repository is built against the words: every answer has a decoy that shares them, and half its questions are asked in the other language. There the list trails the meaning alone, by placing the answer a little lower - but keeps it among the first three as often (hit@3 1.00 both). Without weighing the words by how much of the question they hold, the decoys pushed the answer off the screen: measured when the list was built, in v0.8.0, the answer left the first ten for a third of the questions. A test holds the list to its floors on this set, with the real model.

Asking both halves costs little more than asking the meaning: on the private archive a question took 23 ms through the one list against 12 ms through the meaning alone, the model's reading of the question included - a release build on four threads of a laptop CPU.

Freshness was measured last, on the same sets, whose questions were written with no time in mind: the bonus nooma uses moved MRR by less than a hundredth there, and stronger ones - a fifth or more, halving within a week - began to cost a few hundredths. The constants were measured again in v0.9.0, over the meaning without the language, and stayed: the chosen point is still in the flat region, a few thousandths below its best point.
