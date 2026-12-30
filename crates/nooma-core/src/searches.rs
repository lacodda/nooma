//! The searches a person made, and the ones they keep.
//!
//! A query is a line of text, operators and all (see [`crate::question`]), so
//! that is what is written down: the last ones asked, and the ones given a
//! name. A kept search is asked anew each time - *release plans* is whatever
//! the release plans are today - and says how many of its documents were
//! changed since it was last opened.
//!
//! One file beside the index, `searches.json`. It is the only thing in that
//! directory that is not built from the library, so it is never thrown away
//! with an index of another format; and it leaves the machine as little as
//! the index does.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::library::{Library, unix_now, write_atomically};

/// The format of `searches.json`.
pub const SEARCHES_FORMAT_VERSION: u32 = 1;

/// How many of the last searches are remembered.
pub const REMEMBERED: usize = 200;

/// The searches of one library.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Searches {
    /// The last ones asked, the latest first; each query once.
    #[serde(default)]
    pub past: Vec<Past>,
    /// The ones kept, in the order they were.
    #[serde(default)]
    pub saved: Vec<Saved>,
}

/// A search that was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    /// What was typed.
    pub query: String,
    /// How many documents it showed.
    pub found: usize,
    /// When, in seconds since the epoch.
    pub at: i64,
}

/// A search that is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// What it is called.
    pub name: String,
    /// What it asks.
    pub query: String,
    /// When it was last opened, in seconds since the epoch: what was changed
    /// later is new in it.
    pub opened: i64,
}

/// How many documents a search has now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counted {
    /// Documents that hold every word of it and are what it asks for.
    pub found: usize,
    /// Those of them changed since it was last opened.
    pub new: usize,
}

#[derive(Serialize, Deserialize)]
struct File {
    format_version: u32,
    #[serde(flatten)]
    searches: Searches,
}

/// A query as it is compared with another: spaces and case do not make it
/// another search.
fn same(query: &str) -> String {
    tidy(query).to_lowercase()
}

fn tidy(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Searches {
    /// Writes down that a query was asked. Asked before, it moves to the top.
    pub fn remember(&mut self, query: &str, found: usize) {
        self.remember_at(query, found, unix_now());
    }

    fn remember_at(&mut self, query: &str, found: usize, at: i64) {
        let query = tidy(query);
        if query.is_empty() {
            return;
        }
        self.forget(&query);
        self.past.insert(0, Past { query, found, at });
        self.past.truncate(REMEMBERED);
    }

    /// Takes a query out of the ones asked; returns whether it was there.
    pub fn forget(&mut self, query: &str) -> bool {
        let (before, query) = (self.past.len(), same(query));
        self.past.retain(|past| same(&past.query) != query);
        self.past.len() < before
    }

    /// Keeps a search under a name; without one it is called by its query. A
    /// name that is taken is given to this search.
    pub fn save(&mut self, name: &str, query: &str) -> Option<&Saved> {
        let query = tidy(query);
        if query.is_empty() {
            return None;
        }
        let name = Some(tidy(name)).filter(|name| !name.is_empty()).unwrap_or_else(|| query.clone());
        let saved = Saved {
            name,
            query,
            opened: unix_now(),
        };
        let at = match self.position(&saved.name) {
            Some(at) => {
                self.saved[at] = saved;
                at
            }
            None => {
                self.saved.push(saved);
                self.saved.len() - 1
            }
        };
        self.saved.get(at)
    }

    /// The search kept under this name.
    pub fn named(&self, name: &str) -> Option<&Saved> {
        self.position(name).map(|at| &self.saved[at])
    }

    /// Whether this query is kept, under any name.
    pub fn is_saved(&self, query: &str) -> bool {
        let query = same(query);
        self.saved.iter().any(|saved| same(&saved.query) == query)
    }

    /// Gives a kept search another name; `false` when there is no such
    /// search, or the name is empty or another's.
    pub fn rename(&mut self, name: &str, to: &str) -> bool {
        let to = tidy(to);
        let Some(at) = self.position(name) else { return false };
        if to.is_empty() || self.position(&to).is_some_and(|taken| taken != at) {
            return false;
        }
        self.saved[at].name = to;
        true
    }

    /// Keeps a search no longer; returns it when there was one.
    pub fn remove(&mut self, name: &str) -> Option<Saved> {
        self.position(name).map(|at| self.saved.remove(at))
    }

    /// Notes that a kept search was opened now: what it has is seen.
    pub fn open(&mut self, name: &str) -> bool {
        let Some(at) = self.position(name) else { return false };
        self.saved[at].opened = unix_now();
        true
    }

    fn position(&self, name: &str) -> Option<usize> {
        let name = same(name);
        self.saved.iter().position(|saved| same(&saved.name) == name)
    }
}

impl Library {
    /// The searches made in this library and kept in it.
    pub fn searches(&self) -> Result<Searches> {
        let path = self.root().join("searches.json");
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Searches::default()),
            Err(e) => return Err(Error::io(&path, e)),
        };
        // What cannot be read is said and left as it is: a kept search is a
        // person's own, and nothing builds it again.
        let file: File = serde_json::from_slice(&bytes).map_err(|e| Error::io(&path, e.into()))?;
        if file.format_version > SEARCHES_FORMAT_VERSION {
            let newer = format!("written by a newer nooma (format {})", file.format_version);
            return Err(Error::io(&path, std::io::Error::other(newer)));
        }
        Ok(file.searches)
    }

    /// Changes them: read anew, changed, and written whole, so the window
    /// and the command line do not undo each other.
    pub fn change_searches<T>(&self, change: impl FnOnce(&mut Searches) -> T) -> Result<T> {
        let before = self.searches()?;
        let mut searches = before.clone();
        let out = change(&mut searches);
        if searches != before {
            let file = File {
                format_version: SEARCHES_FORMAT_VERSION,
                searches,
            };
            std::fs::create_dir_all(self.root()).map_err(|e| Error::io(self.root(), e))?;
            write_atomically(
                &self.root().join("searches.json"),
                &serde_json::to_vec_pretty(&file).expect("searches serialize"),
            )?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queries(searches: &Searches) -> Vec<&str> {
        searches.past.iter().map(|past| past.query.as_str()).collect()
    }

    #[test]
    fn a_query_asked_again_moves_to_the_top() {
        let mut searches = Searches::default();
        searches.remember_at("warranty  type:pdf", 4, 1);
        searches.remember_at("lease", 7, 2);
        searches.remember_at(" Warranty type:pdf ", 5, 3);
        searches.remember_at("   ", 0, 4);
        assert_eq!(queries(&searches), ["Warranty type:pdf", "lease"]);
        assert_eq!((searches.past[0].found, searches.past[0].at), (5, 3));
        assert!(searches.forget("LEASE") && !searches.forget("lease"));
        assert_eq!(queries(&searches), ["Warranty type:pdf"]);
    }

    #[test]
    fn only_the_last_are_remembered() {
        let mut searches = Searches::default();
        for n in 0..=REMEMBERED {
            searches.remember(&format!("query {n}"), n);
        }
        assert_eq!(searches.past.len(), REMEMBERED);
        assert_eq!(searches.past[0].query, format!("query {REMEMBERED}"));
        assert_eq!(searches.past.last().unwrap().query, "query 1");
    }

    #[test]
    fn a_kept_search_has_one_name_and_a_name_one_search() {
        let mut searches = Searches::default();
        searches.save("Release plans", "release plan type:md");
        searches.save("", "path:Garden date:2026");
        assert!(searches.save("empty", "  ").is_none());
        assert_eq!(searches.saved.len(), 2);
        assert_eq!(searches.named("path:garden date:2026").unwrap().query, "path:Garden date:2026");
        searches.save("release PLANS", "plan type:md");
        assert_eq!(searches.saved.len(), 2, "a name that is taken is given to the new one");
        assert_eq!(searches.saved[0].query, "plan type:md");
        assert!(searches.is_saved("Plan  type:md") && !searches.is_saved("release plan type:md"));

        assert!(!searches.rename("release plans", "path:Garden date:2026"), "another's name");
        assert!(searches.rename("release plans", "Release Plans"), "its own, written otherwise");
        assert!(searches.rename("path:garden date:2026", "Garden"));
        assert!(searches.remove("garden").is_some() && searches.remove("garden").is_none());
        assert_eq!(searches.saved[0].name, "Release Plans");
    }

    #[test]
    fn they_are_kept_beside_the_index_and_a_damaged_file_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open_at(dir.path().join("store")).unwrap();
        assert_eq!(library.searches().unwrap(), Searches::default());
        library.change_searches(|searches| searches.forget("nothing")).unwrap();
        let file = library.root().join("searches.json");
        assert!(!file.exists(), "nothing changed, nothing written");
        library.change_searches(|searches| searches.remember("lease", 3)).unwrap();
        library.change_searches(|searches| searches.save("Lease", "lease").cloned()).unwrap();
        let read = library.searches().unwrap();
        assert_eq!((read.past.len(), read.saved.len()), (1, 1));

        std::fs::write(&file, "{ not json").unwrap();
        assert!(library.searches().is_err());
        assert!(library.change_searches(|searches| searches.remember("x", 0)).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
        std::fs::write(&file, r#"{"format_version": 99, "past": [], "saved": []}"#).unwrap();
        assert!(library.searches().unwrap_err().to_string().contains("newer"));
    }
}
