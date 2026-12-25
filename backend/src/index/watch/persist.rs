//! Save the parsed snapshot after publication, at most every
//! `MIN_INTERVAL`, so a burst of edits does not rewrite it on every save.

use crate::index::{graph_enabled, snapshot::Saved, Index};
use crate::workspace::Repo;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MIN_INTERVAL: Duration = Duration::from_secs(30);

pub(super) struct Persist {
    path: Option<PathBuf>,
    repos: Vec<Repo>,
    saved_at: Option<Instant>,
    dirty: bool,
}

impl Persist {
    pub(super) fn new(path: Option<PathBuf>, repos: &[Repo]) -> Self {
        Self {
            path,
            repos: repos.to_owned(),
            saved_at: None,
            dirty: false,
        }
    }

    /// The snapshot saved by an earlier run, if it still matches this project.
    pub(super) fn load(&self) -> Saved {
        self.path
            .as_deref()
            .and_then(|path| Saved::load(path, &self.repos, graph_enabled()))
            .unwrap_or_default()
    }

    /// Record that the published snapshot differs from the saved one.
    pub(super) fn changed(&mut self) {
        self.dirty = true;
    }

    /// Save `index` if it changed and the last save is old enough. The first
    /// save of a session is immediate, so a fresh parse survives a crash.
    pub(super) fn save_due(&mut self, index: &Index) {
        let due = self
            .saved_at
            .is_none_or(|saved| saved.elapsed() >= MIN_INTERVAL);

        let Some(path) = self.path.as_deref().filter(|_| self.dirty && due) else {
            return;
        };

        if let Err(error) = index.save_parsed(path, &self.repos, graph_enabled()) {
            eprintln!("Could not save parsed index: {error}");
        }

        self.dirty = false;
        self.saved_at = Some(Instant::now());
    }
}
