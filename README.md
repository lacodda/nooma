<p align="center"><img src="https://github.com/lacodda/nooma/raw/main/assets/banner.svg" alt="nooma - local search by meaning" width="720"></p>

> Local search that finds a file by what it is about. Nothing leaves your machine.

<p align="center">
  <a href="https://github.com/lacodda/nooma/actions"><img src="https://img.shields.io/github/actions/workflow/status/lacodda/nooma/ci.yml?style=flat-square" alt="CI"></a>
  <a href="https://github.com/lacodda/nooma/blob/main/LICENSE"><img src="https://img.shields.io/github/license/lacodda/nooma?style=flat-square" alt="License"></a>
</p>

You remember the meaning, not the words: *"the note about fixing permissions on that ini file"*, *"the PDF with the warranty terms"*. Windows Search wants the exact string — the one thing you have forgotten. `nooma` takes the description.

The name is Greek — *νόημα*, thought, meaning, the thing that was meant.

## Why hybrid, not just semantic

Pure semantic search demos beautifully and fails on real work. It will find *"something about losing a close friend"* and then lose *"the file mentioning invoice 7743013902"*. Exact strings, numbers and identifiers are full-text work.

So `nooma` runs two indexes and merges them:

- **`tantivy`** — full-text, for exact matches
- **`usearch`** — vector index, for meaning
- Hybrid ranking fuses both into one list

This is a condition of the product being usable, not a refinement scheduled for later.

## Offline by construction

Embeddings run locally on the CPU through ONNX Runtime. The model downloads once, when you run `nooma model fetch`, pinned to the byte; after that there is no network path for your content at all - the library that reads your files has no HTTP client among its dependencies, and a test holds it to that. No cloud, no API keys, no telemetry — the same stance as [sefy](https://github.com/lacodda/sefy).

There is exactly one exception, and it is not in the default build: `--prose` can add a generated paragraph saying what a module is for, by asking the [Claude Code](https://claude.com/claude-code) CLI you installed, under your own subscription. It needs `--features prose` to exist at all, `--prose` to run, and it labels everything it writes. The released binaries are default builds, so the code is not in them: they answer `--prose` with `error: unexpected argument`, which is what a flag compiled out looks like.

## What works today

v0.18.0 searches your folders two ways at once - by the words in them and by what they mean - and answers with one list, across Russian, English and Spanish. Point it at notes, text files, PDFs, Word documents, books, screenshots and scans, or an Obsidian vault, and search from a window with one field or from the shell:

<p align="center"><img src="https://github.com/lacodda/nooma/raw/main/assets/screenshot.png" alt="The nooma window: one field in the title bar, one list of results marked by the half that found each - Russian notes found for an English question marked another language, the sentence that answered highlighted - and beside it the PDF selected, read at its page among the pages around it, the words of the question marked, with Open, Show in folder and Copy as quote under it" width="720"></p>

```
$ nooma source add ~/Notes
$ nooma index
$ nooma find "espresso machine warranty" --limit 3
Appliance receipts · March (words + meaning 0.90)
  ~/Notes/home/appliance-receipts.md:5
  Filed the warranty claim for the espresso machine on 14 March…

Гарантийный ремонт (meaning 0.88, another language)
  ~/Notes/home/гарантия.md:3
  Кофемашину приняли в сервис по гарантии: понадобились чек и серийный номер…

Kitchen appliances · Espresso setup (meaning 0.83)
  ~/Notes/home/kitchen-appliances.md:5
  …the seller promises a replacement part under guarantee.
```

Any form of a word finds the others; the meaning finds the notes in words they do not use - a guarantee, a repair - and in the other language, and every row it found shows the sentence that answered. Each document appears once, marked by the halves that found it; on the author's own archive the one list beats either half alone. Paste a paragraph into the window - or give it to `nooma similar` - to find what else says the same.

A name is found whole, whatever is typed around it: an invoice's number, a setting, a path, the short hash of a commit. The query narrows itself where you type it - `type:pdf`, `date:2025`, `path:Papers`, `"a phrase"`, `-word` - in the window and in the shell alike, and `like:lease.pdf` finds the documents nearest to one you have, saying which of them it already links to:

```
$ nooma find "warranty type:pdf date:2024.."
$ nooma find "like:lease.pdf type:md"
$ nooma find                      # the files changed last
$ nooma saved add "Release plans" "release plan type:md"
$ nooma saved                     # each with how many it has, and how many are new
```

A PDF is read page by page: its result names the page the answer is on and the chapter its bookmarks give, and a word the typesetter broke across two lines is found whole. On Windows a scanned page is read by the OCR Windows ships with, and so are screenshots and photos of pages: they are found by their words, in whichever installed language they are in, and a row read so is marked OCR.

A Word document is read under its headings, a book under its table of contents, and a book is found by its author too. A file is what its bytes say, not its name: a PDF a browser saved as `invoice` is a PDF. A note saved in Windows-1251 or KOI8-R is read in its encoding, and the index says which encodings it had to guess.

The row selected is read beside the list, in its document: the passage found whole among its neighbours, a note drawn as a note - headings, tasks, tables, Obsidian's links and callouts. `Enter` opens it at the place it was found, in the program that opens it anyway: an editor at the line, a PDF reader at the page, a note of a vault in Obsidian at its heading. `Ctrl+Shift+C` takes the passage away as a quote, with the file and line under it.

The index keeps up by itself: the window watches the folders and reads a note a moment after it is saved, below your other programs, and holds while a laptop runs on its battery - `nooma index --watch` does the same in a shell. What it could not read - a PDF under a password, a file too large - is listed with why, in the window and by `nooma health`.

The model runs on your CPU and is fetched once, when you ask: a button in the window, `nooma model fetch` in the shell. The first reading of a large library takes an hour or so; it runs in the background, and search answers over what is read meanwhile. `nooma eval` measures each half and the list against questions whose answers you know, on your own folders.

The repository index from earlier versions is still here: `nooma repo` reads a git repository into symbols, imports, module summaries and commit history - a commit found by a word, a path or what its message means - for [rigger](https://github.com/lacodda/rigger), [furca](https://github.com/lacodda/furca) and scripts. And the library underneath answers another program for one folder: [provider](https://lacodda.github.io/nooma/reference/provider/).

## Install

On Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/lacodda/nooma/main/tools/install.ps1 | iex
```

On macOS and Linux:

```console
$ curl -fsSL https://raw.githubusercontent.com/lacodda/nooma/main/tools/install.sh | sh
```

That is the `nooma` command, from the latest release, for your own account. The window comes as an installer on the [release page](https://github.com/lacodda/nooma/releases/latest); [Getting Started](https://lacodda.github.io/nooma/getting-started/) has the rest.

## Status

v0.18.0: notes, text, PDF, Word, EPUB and scans, searched by words and by meaning into one list, across Russian, English and Spanish; names found whole, searches narrowed by type, date and folder and kept under a name; every row says why it was found, and copies of one text are one row. The index format still changes between versions and rebuilds itself. See the [changelog](https://github.com/lacodda/nooma/blob/main/CHANGELOG.md) for what has shipped, and [CONTRIBUTING.md](https://github.com/lacodda/nooma/blob/main/CONTRIBUTING.md) for the build.

## License

MIT (c) [Kirill Lakhtachev](https://lacodda.com)
