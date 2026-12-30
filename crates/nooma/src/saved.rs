//! `nooma saved` — the searches kept under a name, the same ones the window
//! keeps.

use anyhow::{Result, bail};
use clap::{Args, Subcommand};
use nooma_core::{Counted, Library, Question};

use crate::library::{StoreArgs, refresh};

/// The searches kept under a name.
#[derive(Debug, Args)]
pub struct SavedArgs {
    #[command(subcommand)]
    command: Option<SavedCommand>,
    /// Print machine-readable JSON instead of a report
    #[arg(long)]
    json: bool,
    /// Count in the stored index without bringing it up to date
    #[arg(long)]
    no_refresh: bool,
    #[command(flatten)]
    store: StoreArgs,
}

#[derive(Debug, Subcommand)]
enum SavedCommand {
    /// Keep a search; a name that is taken is given to this one
    Add {
        /// What to call it
        name: String,
        /// What it asks, as `nooma find` takes it
        #[arg(allow_hyphen_values = true)]
        query: String,
    },
    /// Keep a search no longer
    Remove {
        /// What it is called
        name: String,
    },
}

pub fn run(args: SavedArgs) -> Result<()> {
    let library = args.store.open()?;
    match args.command {
        Some(SavedCommand::Add { name, query }) => {
            let Some(saved) = library.change_searches(|searches| searches.save(&name, &query).cloned())? else {
                bail!("there is nothing to keep: the query is empty");
            };
            println!("saved {:?}: {}", saved.name, saved.query);
            Ok(())
        }
        Some(SavedCommand::Remove { name }) => {
            let Some(saved) = library.change_searches(|searches| searches.remove(&name))? else {
                bail!(unknown(&library, &name)?);
            };
            println!("removed {:?}", saved.name);
            Ok(())
        }
        None => list(&library, args.json, args.no_refresh),
    }
}

/// The query kept under a name, which is opened by asking for it.
pub fn open(library: &Library, name: &str) -> Result<String> {
    let query = library.change_searches(|searches| {
        searches.open(name);
        searches.named(name).map(|saved| saved.query.clone())
    })?;
    match query {
        Some(query) => Ok(query),
        None => bail!(unknown(library, name)?),
    }
}

/// What to say of a name nothing is kept under: the names there are.
fn unknown(library: &Library, name: &str) -> Result<String> {
    let names: Vec<String> = library.searches()?.saved.into_iter().map(|saved| saved.name).collect();
    Ok(match names.is_empty() {
        true => format!("no search is saved as {name:?}; none is saved yet: `nooma saved add <name> <query>`"),
        false => format!("no search is saved as {name:?}; there are {}", names.join(", ")),
    })
}

fn list(library: &Library, json: bool, no_refresh: bool) -> Result<()> {
    let saved = library.searches()?.saved;
    if !no_refresh && !saved.is_empty() {
        refresh(library)?;
    }
    let finder = library.finder()?;
    let mut rows = Vec::with_capacity(saved.len());
    for saved in saved {
        let counted = match &finder {
            Some(finder) => finder.count(&Question::read(&saved.query), saved.opened)?,
            None => Some(Counted::default()),
        };
        rows.push((saved, counted));
    }
    if json {
        let saved: Vec<serde_json::Value> = rows
            .iter()
            .map(|(saved, counted)| {
                serde_json::json!({
                    "name": saved.name,
                    "query": saved.query,
                    "opened": saved.opened,
                    "found": counted.map(|counted| counted.found),
                    "new": counted.map(|counted| counted.new),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "saved": saved }))?);
        return Ok(());
    }
    if rows.is_empty() {
        println!("no saved searches: `nooma saved add <name> <query>` keeps one");
    }
    for (saved, counted) in rows {
        match counted {
            Some(Counted { found, new: 0 }) => println!("{} ({found} found)", saved.name),
            Some(Counted { found, new }) => println!("{} ({found} found, {new} new)", saved.name),
            None => println!("{}", saved.name),
        }
        println!("  {}", saved.query);
    }
    Ok(())
}
