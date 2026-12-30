# Changelog

All notable changes to this project are documented in this file.

## [0.19.0] - 2026-12-30

### Bug Fixes
- Do not call what is like a document a miss of its words
- Give nested pieces of an excerpt keys of their own

### Build
- Update serde_json to 1.0.157
- Update serde to 1.0.230
- Take the fixed css-what and domutils

### CI
- Publish lacodda-ocr from the tag
- Check a push by what it can have broken

### Documentation
- Take the picture again from v0.18.0
- Names, operators and similar documents, and the model measured again

### Features
- Find a name whole, whatever is typed around it
- Keep a decoy in the question's language below the answer
- Find an answer across Spanish as across Russian
- Narrow a search by type, date and path
- Keep a search under a name
- Find the documents nearest to one of the library

### Refactoring
- Share one model between searches and updates in one place

### Testing
- Read each language into a list of its own

### Breaking Changes

the index format is 9. The full-text index is built
again at the first update, about half a minute for a thousand
documents; the vectors stay.

## [0.18.0] - 2026-12-05

### Features
- Show copies of one text as one row
- Say when a list is only the nearest in meaning

### Breaking Changes

FULLTEXT_FORMAT_VERSION is 8, and the full-text index
is built again from the files by the next update. Vectors are kept.
`Ranked` has a new field, `copies`, and `Hit` a new one, `print`.

## [0.17.0] - 2026-11-25

### Build
- Take the week's patch releases

### Features
- Read paths when asked, rank commits by meaning
- Add a full-text provider for one folder

### Testing
- Keep the fixture's file modes out of the disk's hands

### Breaking Changes

HISTORY_FORMAT_VERSION is 2, and a repository's stored
history is read again in full by the next `nooma repo history`. Nothing
is lost and nothing needs doing.

## [0.16.0] - 2026-11-24

### Build
- Adopt the line's standard

### CI
- Release by furca's engine, and install what went out

### Features
- Install nooma with one line

## [0.15.0] - 2026-11-15

### Bug Fixes
- Read a part's heading as its name, not its first words
- Read UTF-8 with a stray zero byte as the text it is
- Mark a link or a tag as the mark it is under

### Build
- Bring the stack up to date

### Documentation
- Say what v0.15.0 does, the status in two lines

### Features
- The engine's own overlay scrollbars
- Name declarations without a body and their cfg
- Show the sentence that answered for every row the meaning found

### Breaking Changes

CHUNKER_VERSION is 4, and a repository index built
by an earlier nooma is parsed again in full the first time it is
read. Nothing is lost and nothing needs doing.

## [0.14.0] - 2026-11-03

### Bug Fixes
- Find a desktop entry's program on the PATH

### Documentation
- Describe reading what was found and opening it at the place

### Features
- Read the row selected in its document and open it there

### Breaking Changes

the full-text index is format 7, the line a chunk
starts on a fast field; an index of format 6 is built again by the
next update.

## [0.13.0] - 2026-11-02

### Documentation
- Describe keeping up with the folders and the health of the index

### Features
- Keep the index up with the folders as they change

### Breaking Changes

the full-text index format is 6, which keeps what each
file could not give. An index built by an earlier nooma is rebuilt on
the next update; the vectors are kept. In nooma-core Unread has
TooLarge, Locked and Unopened, the PDF, Word and EPUB readers return
Unread, Skipped carries why and size, UpdateReport.unrecognized holds
Unrecognized, and Status.indexed_at is when the index last changed. The
JSON of index gives each skipped file why and size and lists only the
files that update tried; `nooma health` lists all of them.

## [0.12.0] - 2026-10-28

### Build
- Update the stack

### Documentation
- Describe pictures and scans

### Features
- Read the text in pictures and scanned pages

### Breaking Changes

the full-text index format is 5, which records the
chunks read by OCR. An index built by an earlier nooma is rebuilt on the
next update, and where there is OCR every PDF is read again. In
nooma-core DocKind has Image, Chunk and Paged carry recognized, Unread
has NoText, Opened has unrecognized and UpdateReport carries recognized
and unrecognized. The JSON of index prints recognized and unrecognized,
and a hit's kind may be image, with recognized when OCR read it.

## [0.11.0] - 2026-10-21

### Bug Fixes
- Link clang's runtime for the model on macOS

### Build
- Update the stack

### Documentation
- Describe Word documents, books and encodings

### Features
- Read Word documents, books and text in any encoding

### Breaking Changes

the full-text index goes to format 4 and is built
again on the next update, vectors kept. The new rules stem some
English words otherwise - added is add, no longer ad.

in nooma-core DocKind has Docx and Epub and no
longer has of(), since a name no longer decides a kind - reading
does; UpdateReport carries guessed. The JSON of index prints guessed,
and a hit's kind may be docx or epub. Text that is not UTF-8 is read
rather than skipped.

## [0.10.0] - 2026-10-16

### Documentation
- Describe PDF search

### Features
- Find a PDF at its page

### Breaking Changes

the full-text index goes to format 3 and is built
again on the next update. In nooma-core the Chunk and Hit structs
carry a page, DocKind has Pdf and a size limit of its own in place
of the MAX_FILE_BYTES constant, and UpdateReport carries textless.
The JSON of find and similar prints page for a PDF, and the JSON of
index prints textless.

## [0.9.0] - 2026-10-12

### Build
- Update the stack

### Documentation
- Describe search across languages

### Features
- Find a document in the other language

### Breaking Changes

the vector index goes to format 2 and is rebuilt
from the stored vectors on the next update, with nothing read again.
In nooma-core Model::language is required, hybrid::similar takes the
passage text, Hit carries closest and Ranked carries across; the JSON
of find and similar prints both.

## [0.8.0] - 2026-10-08

### Bug Fixes
- Let a waiting search have the model on every system

### Documentation
- Describe one list from two halves

### Features
- Rank the words and the meaning as one list
- Show one list from both halves

### Testing
- Watch every stored format since the last tag

### Breaking Changes

the full-text index goes to format 2 - every chunk
keeps its file's modification time and every searched field - and is
rebuilt on the next update, in seconds; the vectors are kept. In
nooma-core the full-text search returns Matched, with the share of the
query each hit holds and all_words, and every Hit carries modified.
The JSON of find prints one hits list of ranked documents, each with
the place the words and the meaning gave it, plus all_words; meaning
no longer carries hits. The JSON of similar prints the same shape.

## [0.7.0] - 2026-10-05

### Documentation
- Describe the vector index, the two lists and search by example

### Features
- Search by meaning through a graph index over the vectors
- Search by meaning beside the words, read in the background

### Breaking Changes

in nooma-core, the vector store and its index are
behind the `semantic` feature; `Library::semantic` takes a `Model`
and returns `Option<SemanticIndex>` that answers over what it covers
instead of failing; `Embedder` is split into `Model` and `Embedder`,
and `Error::VectorsBehind` counts documents. `nooma find --json` adds
`meaning`, and `nooma index --json` adds `vectors`.

## [0.6.0] - 2026-09-26

### Bug Fixes
- Keep a Rust doc above its attributes, and test-only items off the surface

### CI
- Fetch the model once and lint the core without its runner

### Documentation
- Describe search by meaning and how the model was chosen

### Features
- Keep what nooma builds in the machine's local data directory
- Pin the embedding models, fetch them in one crate, keep vectors per model
- Add `nooma model` and `nooma eval`

### Breaking Changes

the repository index chunker is now 3. The first read
after upgrading reparses every file to rebuild its summary; there is
nothing to do by hand.

on Windows the library and the repository indexes move
from %APPDATA%\lacodda\nooma\data to %LOCALAPPDATA%\lacodda\nooma\data.
Nothing is carried over: add your sources again with `nooma source add`,
or move the `library` folder across before the first run. Repository
indexes rebuild on their own at the next `nooma repo` command. Linux and
macOS are unaffected.

## [0.5.0] - 2026-09-23

### Features
- Search folders of text through a stemmed full-text index
- Search your folders from a window

### Performance
- Keep the index open between searches

### Documentation
- Say how to check a default build, with a check that works
- Describe document search, the window and the build

### CI
- Build the window and ship it as installers

## [0.4.0] - 2026-09-20

### Features
- Describe a module in prose with your own Claude Code

### Testing
- Fail when a stored version bump ships unmarked

## [0.3.0] - 2026-09-19

### Features
- Summarize a module and read commit messages as documents
- Add `repo summary` and `repo history`

### Bug Fixes
- Keep tool directives and comment margins out of a summary

### Miscellaneous Tasks
- Update the stack before v0.3.0

### Breaking Changes

the chunker version is 2, so the first `nooma repo index` after
upgrading reparses every file. Nothing has to be deleted and no command
changes: a file's bytes do not move when the rules for reading it do, so
without the bump an index built before summaries existed would be reused
and every file in it would answer "no summary" forever.

`FileIndex` gains `summary`, which is `None` only for a file the parser
could not read. Commit history is stored in its own file beside the
index, under its own format number.

## [0.2.0] - 2026-09-18

### Documentation
- Describe revisions and the incremental pass

### Features
- Reparse only the files whose contents changed

### Breaking Changes

the stored index format is 2; a format 1 index is
refused and rebuilt on the next `nooma repo index`. `RepoIndex::commit`
is now `RepoIndex::revision.commit`, and `--json` gains `dirty` on every
subcommand plus the per-pass counts on `index`.

## [0.1.0] - 2026-09-18

### Bug Fixes
- Declare the MSRV that actually builds

### CI
- Build the workspace, and make a tag produce a release

### Documentation
- Make the readme a shopfront
- Drop the duplicate heading, add the badges
- Put up the docs site and document `nooma repo`
- Add the changelog for v0.1.0

### Features
- Scaffold the project
- Add the lacodda line mark and derived assets
- Index a repository into symbols, imports and dependencies
