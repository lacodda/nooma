//! nooma — local semantic search over your files.
//!
//! Two indexes are queried together: `tantivy` for exact matches and a vector
//! index for meaning. Neither half alone is the product — see
//! `docs/adr/0001-hybrid-index.md`.
//!
//! `nooma index` reads the folders added with `nooma source add` into both
//! halves, and with `--watch` keeps them up to date as files change; `nooma
//! health` says what it could not read; `nooma find` searches them by the
//! words of a query and by its meaning, and `nooma similar` by the meaning
//! of a whole passage; `nooma saved` keeps searches under a name. `nooma model` fetches the embedding model the vector half runs,
//! and `nooma eval` measures both halves against questions with known
//! answers; `nooma repo` reads a git work tree into symbols, imports and
//! module dependencies. The window is a separate binary, `nooma-app`, over
//! the same library.

mod eval;
mod library;
mod meaning;
mod model;
#[cfg(feature = "prose")]
mod prose;
mod repo;
mod saved;

use clap::{Parser, Subcommand};

/// Local search that finds a file by what it is about.
#[derive(Debug, Parser)]
#[command(name = "nooma", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Find documents by the words of a query, and by what it means
    Find(library::FindArgs),
    /// Find documents that say what a passage says
    Similar(library::SimilarArgs),
    /// List, keep and remove searches under a name
    Saved(saved::SavedArgs),
    /// Bring the index and the vectors up to date with the folders
    Index(library::IndexArgs),
    /// Add, remove and list the folders nooma searches
    Source(library::SourceArgs),
    /// Say what the index could not read, and why
    Health(library::HealthArgs),
    /// List, fetch and remove the embedding models
    Model(model::ModelArgs),
    /// Measure search against questions whose answers are known
    Eval(eval::EvalArgs),
    /// What is in a repository: symbols, imports and module dependencies
    Repo(repo::RepoArgs),
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Find(args) => library::find(args),
        Command::Similar(args) => library::similar(args),
        Command::Saved(args) => saved::run(args),
        Command::Index(args) => library::index(args),
        Command::Source(args) => library::source(args),
        Command::Health(args) => library::health(args),
        Command::Model(args) => model::run(args),
        Command::Eval(args) => eval::run(args),
        Command::Repo(args) => repo::run(args),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        // The chain is printed, not just the outermost message: "the stored
        // index could not be read" without the parse error underneath tells
        // nobody which byte was wrong.
        Err(error) => {
            eprintln!("nooma: {error}");
            for cause in error.chain().skip(1) {
                eprintln!("  caused by: {cause}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}
