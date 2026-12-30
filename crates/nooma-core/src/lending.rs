//! One model, shared by the searches and by the update of the vectors.
//!
//! A model takes half a gigabyte and two seconds to load, so a program keeps
//! one. Two things want it at once: a search, for the milliseconds of reading
//! a query, and the update of the vectors, for minutes or hours of reading
//! passages. The update borrows it a batch at a time and gives it back
//! between, and before each batch lets every search that is waiting go first.
//!
//! The waiting searches are counted for that, rather than left to the lock: a
//! mutex need not be fair - on macOS it is not - and an update that takes the
//! model straight back starves a search for batch after batch.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::embed::{Embedder, Model, OnnxEmbedder, Role};
use crate::error::{Error, Result};
use crate::library::indexing_threads;
use crate::model::ModelSpec;
use crate::neutral::LanguageAxes;

/// How long a batch of the update waits for searches to finish before it goes
/// on regardless: searches asked without a pause must not stop the vectors
/// from ever being computed.
const YIELD_LIMIT: Duration = Duration::from_secs(2);

/// A model's identity, copied out: the index is opened and the vectors' store
/// named while the model itself is busy reading, or not loaded yet.
#[derive(Debug, Clone)]
pub struct Described {
    id: String,
    recipe: String,
    dimensions: usize,
    language: Option<LanguageAxes>,
}

impl Described {
    /// What a model says of itself.
    pub fn of(model: &dyn Model) -> Self {
        Self {
            id: model.model_id().to_string(),
            recipe: model.recipe(),
            dimensions: model.dimensions(),
            language: model.language().cloned(),
        }
    }
}

impl Model for Described {
    fn model_id(&self) -> &str {
        &self.id
    }

    fn recipe(&self) -> String {
        self.recipe.clone()
    }

    fn dimensions(&self) -> usize {
        self.dimensions
    }

    fn language(&self) -> Option<&LanguageAxes> {
        self.language.as_ref()
    }
}

/// Where a model is loaded from the first time it is wanted.
struct Source {
    spec: &'static ModelSpec,
    /// The directory of the models; none when the machine has no place for
    /// them.
    models: Option<PathBuf>,
}

/// A model kept to be shared.
pub struct Lending {
    model: Described,
    /// `None` for a model that was given loaded.
    source: Option<Source>,
    held: Mutex<Option<Box<dyn Embedder + Send>>>,
    loaded: AtomicBool,
    /// Searches that wait for the model, or use it.
    searching: AtomicUsize,
}

impl Lending {
    /// Shares a model that is loaded.
    pub fn of(embedder: Box<dyn Embedder + Send>) -> Self {
        Self {
            model: Described::of(&*embedder),
            source: None,
            held: Mutex::new(Some(embedder)),
            loaded: AtomicBool::new(true),
            searching: AtomicUsize::new(0),
        }
    }

    /// Shares a model of the catalogue, loaded the first time it is wanted.
    /// It may not be in `models` yet: it is looked for each time until it is.
    pub fn from_disk(spec: &'static ModelSpec, models: Option<PathBuf>) -> Self {
        Self {
            model: Described::of(spec),
            source: Some(Source { spec, models }),
            held: Mutex::new(None),
            loaded: AtomicBool::new(false),
            searching: AtomicUsize::new(0),
        }
    }

    /// What the model is, known without waiting for it.
    pub fn model(&self) -> &Described {
        &self.model
    }

    /// Whether there is a model to run: one loaded, or one on disk.
    pub fn is_here(&self) -> bool {
        self.loaded.load(Ordering::Acquire) || self.files().is_some()
    }

    /// Where the model's files are, when all of them are.
    fn files(&self) -> Option<(&'static ModelSpec, &PathBuf)> {
        let source = self.source.as_ref()?;
        let models = source.models.as_ref()?;
        source.spec.missing(models).is_empty().then_some((source.spec, models))
    }

    /// Counts a search until what is returned is dropped - when the search
    /// has answered or failed. Taken on the search's first line: the update
    /// steps aside for one that waits as for one that reads.
    #[must_use = "a search is counted for as long as this is kept"]
    pub fn search(&self) -> Searching<'_> {
        self.searching.fetch_add(1, Ordering::AcqRel);
        Searching(&self.searching)
    }

    /// Runs something with the model, loading it first if it is not; `None`
    /// when there is none.
    pub fn with<T>(&self, run: impl FnOnce(&mut dyn Embedder) -> Result<T>) -> Result<Option<T>> {
        // A search that panicked left the model as it was: it only reads.
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if held.is_none() {
            let Some((spec, models)) = self.files() else { return Ok(None) };
            *held = Some(Box::new(OnnxEmbedder::load(spec, models, indexing_threads())?));
            self.loaded.store(true, Ordering::Release);
        }
        let embedder = held.as_mut().expect("loaded above");
        run(embedder.as_mut()).map(Some)
    }

    /// One text as the model reads it; `None` when there is no model.
    pub fn read(&self, text: &str, role: Role) -> Result<Option<Vec<f32>>> {
        self.with(|embedder| Ok(embedder.embed(&[text], role)?.pop().unwrap_or_default()))
    }

    /// The model as the update of the vectors takes it: a batch at a time.
    pub fn lent(&self) -> Lent<'_> {
        Lent(self)
    }
}

impl std::fmt::Debug for Lending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lending").field("model", &self.model.id).finish_non_exhaustive()
    }
}

/// One search counted; see [`Lending::search`].
#[derive(Debug)]
pub struct Searching<'a>(&'a AtomicUsize);

impl Drop for Searching<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The model borrowed a batch at a time; see [`Lending::lent`].
#[derive(Debug)]
pub struct Lent<'a>(&'a Lending);

impl Model for Lent<'_> {
    fn model_id(&self) -> &str {
        self.0.model.model_id()
    }

    fn recipe(&self) -> String {
        self.0.model.recipe()
    }

    fn dimensions(&self) -> usize {
        self.0.model.dimensions()
    }

    fn language(&self) -> Option<&LanguageAxes> {
        self.0.model.language()
    }
}

impl Embedder for Lent<'_> {
    fn embed(&mut self, texts: &[&str], role: Role) -> Result<Vec<Vec<f32>>> {
        let asked = Instant::now();
        while self.0.searching.load(Ordering::Acquire) > 0 && asked.elapsed() < YIELD_LIMIT {
            std::thread::sleep(Duration::from_millis(1));
        }
        let read = self.0.with(|embedder| embedder.embed(texts, role))?;
        read.ok_or_else(|| Error::Embedding("the model is gone".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads anything as one number.
    struct One;

    impl Model for One {
        fn model_id(&self) -> &str {
            "one"
        }

        fn dimensions(&self) -> usize {
            1
        }

        fn language(&self) -> Option<&LanguageAxes> {
            None
        }
    }

    impl Embedder for One {
        fn embed(&mut self, texts: &[&str], _: Role) -> Result<Vec<Vec<f32>>> {
            Ok(vec![vec![1.0]; texts.len()])
        }
    }

    /// A search counted as waiting holds the update off the model until it is
    /// done: the hand-over does not rest on the mutex being fair.
    #[test]
    fn the_update_steps_aside_for_a_waiting_search() {
        let lending = Lending::of(Box::new(One));
        let done = AtomicBool::new(false);
        let search = lending.search();
        std::thread::scope(|scope| {
            let update = scope.spawn(|| {
                lending.lent().embed(&["a passage"], Role::Passage).unwrap();
                done.store(true, Ordering::Release);
            });
            std::thread::sleep(Duration::from_millis(300));
            assert!(!done.load(Ordering::Acquire), "the update took the model while a search waited");
            drop(search);
            update.join().unwrap();
        });
        assert!(done.load(Ordering::Acquire));
        assert_eq!(lending.searching.load(Ordering::Acquire), 0, "a search done is not counted");
    }

    /// But not for ever: a count that never falls slows the update and does
    /// not stop it.
    #[test]
    fn searches_without_a_pause_do_not_stop_the_update() {
        let lending = Lending::of(Box::new(One));
        let _search = lending.search();
        let asked = Instant::now();
        lending.lent().embed(&["a passage"], Role::Passage).unwrap();
        assert!(asked.elapsed() >= YIELD_LIMIT);
    }

    #[test]
    fn a_model_that_is_not_on_disk_is_described_and_not_run() {
        let dir = tempfile::tempdir().unwrap();
        let spec = ModelSpec::default_model();
        for models in [None, Some(dir.path().to_path_buf())] {
            let lending = Lending::from_disk(spec, models);
            assert_eq!((lending.model().model_id(), lending.is_here()), (spec.id, false));
            assert!(lending.read("a query", Role::Query).unwrap().is_none());
            assert!(lending.lent().embed(&["a passage"], Role::Passage).is_err());
        }
        assert!(Lending::of(Box::new(One)).is_here());
    }
}
