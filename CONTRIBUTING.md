# Contributing to nooma

## Layout

The repository is a cargo workspace of five crates:

- **`crates/nooma-core`** — the indexing library: repositories, the document library, the model catalogue, the vector store and its index, and the evaluation. No UI, no window, no network path. This is where the work is. Its `semantic` feature adds everything about vectors - the model runner (ONNX Runtime, linked statically), the store and the graph searched over it (`usearch`, C++ built from source); it is off by default, so a consumer that only reads repositories builds and links neither.
- **`crates/nooma-fetch`** — fetches an embedding model, pinned by commit and hash. The one crate in the workspace that opens a connection; a test (`crates/nooma-core/tests/offline.rs`) holds `nooma-core` to having no HTTP client or TLS among its dependencies at all.
- **`crates/lacodda-ocr`** — text in pictures and in scanned PDF pages, read by the OCR Windows ships with. Other products of the line take it from [crates.io](https://crates.io/crates/lacodda-ocr).
- **`crates/nooma`** — the command-line binary.
- **`app/src-tauri`** — the window, `nooma-app`: a Tauri 2 shell around the same library. Its frontend is `app/`, React on the line's design system, [dowel](https://github.com/lacodda/dowel).

They share one version, and `nooma-core` is not versioned apart from the product it belongs to. The exception is `lacodda-ocr`, whose version is its own ([ADR 0011](docs/adr/0011-lacodda-ocr-in-this-workspace.md)).

## Building

```
cargo build --release
cargo run -- find "query"
```

The window needs Node 22 and pnpm 10 besides Rust, and on Linux the webview's headers (`libwebkit2gtk-4.1-dev`):

```
cd app
pnpm install
pnpm tauri dev
```

`NOOMA_STORE=<dir>` points both the window and the CLI at a library other than your own - for a demo corpus, or for trying a change without touching what you search every day. `NOOMA_REPO_STORE=<dir>` does the same for `nooma repo`, whose indexes are kept apart from the library.

ONNX Runtime comes prebuilt and is linked statically; `ort` downloads it while building, never while nooma runs. On Windows the prebuilt library needs the C++ standard library of Visual Studio 2022 17.10 or newer (MSVC 14.40): an older toolset fails to link with `unresolved external symbol __std_find_last_of_trivial_pos_1`, and the cure is updating Visual Studio, not the code. `usearch` is compiled from its C++ source, which takes a C++17 compiler: MSVC on Windows, which the Rust toolchain needs there anyway; `g++` or `clang++` elsewhere.

The tests run the real embedding model rather than skip without it, so fetch it once before the first `cargo test`:

```
cargo run -- model fetch
```

It lands in nooma's own models folder. `NOOMA_MODELS=<dir>` points the tests, the CLI and the window at another one; CI keeps it there between runs.

The gate, which every commit has to pass:

```
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features prose -- -D warnings
cargo clippy -p nooma-core --all-targets -- -D warnings
cargo test && cargo test --features prose
cd app && pnpm lint && pnpm build
```

The third line is the core built on its own, without the model runner - the build a repository reader links, and one nothing else compiles. There is no release build in the gate: with ONNX Runtime linked statically under LTO it takes longer than everything else together, and a gate that slow stops being run. CI makes it once a day and on a release commit - one whose version has no tag yet - on all three systems, and a version is tagged only once that is green. An ordinary push is checked on Windows and Linux; the tests that read by the recognizers of Windows run beside them when something they depend on has changed, and with the daily run in any case. `gh workflow run ci.yml` asks for the whole of it on a branch.

Requires Rust 1.95 or newer. That number is a promise to anyone building from source, not a note about the maintainer's machine: the `msrv` job in CI builds on exactly the version the manifest declares, so raising a toolchain does not quietly raise the floor.

## Adding a language

A language is one row of the table in `crates/nooma-core/src/lang.rs` plus two tree-sitter queries under `src/queries/<language>/`. Nothing else in the crate needs to know about it.

The queries follow a convention:

| Capture | Means |
| --- | --- |
| `@name` | the identifier to record |
| `@kind.function`, `@kind.type`, `@kind.module`, `@kind.constant` | what kind of symbol this is; the capture wraps the whole declaration, which is also the span a nested declaration is tested against |
| `@scope` | a named region that is not itself a declaration — a Rust `impl` block — which lends its span for parenting and stays out of the index |
| `@module` | an import's module path, as written |

Three ways a query goes wrong while still compiling, all of them found the hard way:

- **A predicate outside the pattern's parentheses** is a separate pattern that applies to nothing. `(pattern) (#eq? @x "y")` compiles clean and silently means something else; `((pattern) (#eq? @x "y"))` is the form that works.
- **A `@kind` capture on too wide a node** makes everything below it a child of that symbol. Hang it on the narrowest node that still covers the declaration's body.
- **Two patterns matching one node both fire** — tree-sitter does not fall through to a later pattern. Where a query cannot express the exclusion, duplicates are folded in `symbols.rs` with an explicit precedence.

Add fixtures to `crates/nooma-core/tests/extraction.rs` for every kind the new language declares. A query that compiles proves the node names exist, not that they are the ones a declaration uses.

## A model's language

Vectors are compared without the language they were written in: three directions per model, two measured on the English-Russian pairs in `crates/nooma-core/data/parallel-en-ru.json`, one on the English-Spanish pairs beside them, and kept in `crates/nooma-core/data/axes/<model>.json` (ADR 0008). When the pairs change, a model's recipe changes, or a model is added whose language should be taken out, measure it again with the model on disk:

```
cargo run --release -p nooma-core --features semantic --example language_axes -- multilingual-e5-small
```

and wire a new file into the model's catalogue entry. `cargo test -p nooma-core` fails while an entry was measured on other pairs or another recipe; `cargo test --test meaning` measures the default model's language again and holds the file to it. A model whose language was never measured compares its vectors as they come - measure it with `nooma eval` both ways before taking it out.

## Testing

Fixtures are written for the test. Nothing in the test corpus comes from a real repository or a real archive: nooma indexes personal files, and no fragment of real content belongs in the code, the tests, the fixtures or the screenshots.

The PDFs in `crates/nooma-core/tests/pdf` are made from `source/handbook.html` by `source/make_fixtures.py`: Chrome prints it, as most PDFs are printed - a subset font, a real text layer, Russian hyphenated in a narrow column - and pypdf adds the outline, the metadata title and the two kinds of encryption. Change the HTML and run the script again rather than editing a PDF by hand; it needs Chrome and `pip install pypdf`.

A PDF reader is chosen by what it reads out of PDFs whose text is known, not by how its output looks. Print a corpus whose words you have - the bilingual one in `tests/meaning` will do - in one column, two columns and a narrow hyphenated one, and count the words returned and the pairs of words returned in their order; then read a few real books and papers, Russian ones among them, for what the counts cannot see. ADR 0009 has the numbers that chose `pdf_oxide`.

The Word documents, books and text files in `crates/nooma-core/tests/formats` are written by the programs such files come from, so a reader is not checked against its own author's habits. `source/make_docx.ps1` drives Microsoft Word through COM - headings in built-in styles, whose ids Word writes in its interface's language, a table, a list, a footnote, a text box, a comment, a header, a tracked change, the contents field, a password - and saves without personal information. `source/make_books.py` has pandoc write `source/book.md` as an EPUB 3 and an EPUB 2, and derives a book without contents, one locked by DRM and one with obfuscated fonts. `source/make_encodings.py` encodes one text in the encodings text is found in with Python's codecs, and makes the files whose names say one thing and bytes another. Run the scripts again rather than editing a fixture; they need Word on Windows, pandoc, and Python. A Word reader is scored against the plain text Word itself saves from the same document - ADR 0010 has the numbers that chose `office_oxide`.

The pictures in `crates/lacodda-ocr/tests/images` are made by `source/make_images.py` from the pages beside it: Chrome sets letters in English, Russian and Spanish at 200 dots an inch and a screen at 100%, and Pillow turns the letters into scans - grey, a little turned, a little soft - and makes a photo stored on its side, a picture with a transparent background and one with no text. `tests/pdf/half-scanned.pdf` is a typed page followed by one of those scans. The tests that read them - `lacodda-ocr`'s and `nooma-core`'s `pictures` - run on Windows with the recognizers and spell checkers for English, Russian and Spanish installed, and do not skip without them: add the three languages in Settings > Time & language > Language & region, or as an administrator `Add-WindowsCapability -Online -Name Language.OCR~~~ru-RU~0.0.1.0` and `Language.Basic~~~ru-RU~0.0.1.0` for each. ADR 0012 has the numbers behind how a reading's language is chosen.

<!-- historical versions -->
Green tests are not a verified product. Three defects in v0.1.0 were found only by running the binary against real repositories while 39 tests passed — a Windows path prefix leaking into every output, a type reported once per `impl` block, and a CLI flag that clashed with a positional argument so that no invocation parsed. Run it on something real before calling a version done.
<!-- /historical versions -->

## Principles

**Nothing goes out.** Downloading the embedding model is the only network call, and it is explicit and one-time: `nooma model fetch`, in its own crate. There is no cloud mode, not even opt-in.

**Search quality is measured, not felt.** A change to chunking, stemming, the model or the ranking is run through `nooma eval` - on the bilingual corpus in `crates/nooma-core/tests/meaning`, and on something real.

**Hybrid from the start.** Exact and semantic search are two halves of one feature, not two milestones.

**Indexing stays out of the way.** Background threads at low priority with a CPU ceiling.

**A changed index format is a breaking change.** It ships with a migration path in the changelog, or with a forced reindex the user is told about. An index that is silently misread looks like "search stopped finding things", which is the worst failure this product has.

Architecture decisions are recorded in [`docs/adr/`](docs/adr/).

## Installers

`tools/install.ps1` and `tools/install.sh` are what the README tells a person to run, and they only ever run on somebody else's machine. `crates/nooma/tests/installers.rs` reads them and holds them to what the line learned the hard way - a Windows shell running the Unix script is sent to the PowerShell one, the `PATH` stays an expandable string, a running `nooma.exe` is moved aside before the new one is copied - and to the rest of the repository: the targets they ask for are the ones `release.yml` builds and `release.toml` lists, and the README and Getting Started install with the very lines the scripts name. The `Install` workflow runs them for real, against the latest release when a script changes and against each release as it goes out.

## Releasing

A release is the end of a stage, and [furca](https://github.com/lacodda/furca)'s release engine runs it from [`release.toml`](release.toml): `furca release plan` says what the next release is and what stands in its way, and `furca release run` carries it out - bump, changelog, the format check, commit, push, green CI, tag - then checks the release page and installs the release here, proven by its hash. The notes of every release end with [`.github/release-notes.md`](.github/release-notes.md), a checklist ticked on the release page once the release has reached a machine the way a user gets it and has been run by hand.

`lacodda-ocr` is the one crate here that goes to crates.io. Its version moves when its API does, or when it reads the same picture differently - by hand, in the commit that makes the change: `version` in `crates/lacodda-ocr/Cargo.toml`, the `lacodda-ocr` line under `[workspace.dependencies]` in the root manifest, and `Cargo.lock`. The next nooma tag then publishes it: the `Publish` workflow waits for the release to go out, asks crates.io whether it has the version, and passes without publishing when it does. It signs in by trusted publishing, so there is no token to keep, and crates.io takes the crate from nowhere else. `gh workflow run publish.yml -f tag=vX.Y.Z` repeats it for a tag that is already out.

## Dependencies

Updated by hand, at most once a week, in a commit of their own - Dependabot is off on purpose ([ADR 0013](docs/adr/0013-dependabot-is-off.md)). The `Audit` workflow fails on a published advisory, and on a dependency whose license is not on the accepted list in [`deny.toml`](deny.toml).

## Assistant files

Instructions for coding assistants - `CLAUDE.md`, `AGENTS.md`, `.claude/`, `.cursor/` and the like - stay on the machine they were written for, and `.gitignore` keeps them out of the repository. What anyone needs to know about the project, human or agent, is in this file and in [`llms.txt`](llms.txt).

## Conduct and security

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md). A vulnerability is reported privately, as [SECURITY.md](SECURITY.md) describes - never in a public issue.
