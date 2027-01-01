//! Periodic git-revision and cited-source watcher for Knowledge freshness.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::error::LearningError;
use crate::knowledge::freshness::{capture_repositories, mark_stale_artifacts};
use crate::knowledge::store::KnowledgeStore;

/// Tracks cited `(repo, path)` pairs across artifacts and detects stale revisions on scan.
pub struct KnowledgeWatcher {
    store: KnowledgeStore,
    roots: Vec<PathBuf>,
    state: Arc<Mutex<WatchState>>,
}

#[derive(Default)]
struct WatchState {
    watched_files: BTreeMap<String, BTreeSet<String>>,
    last_commits: BTreeMap<String, String>,
    stopped: bool,
}

impl KnowledgeWatcher {
    pub fn new(store: KnowledgeStore, roots: Vec<PathBuf>) -> Self {
        Self {
            store,
            roots,
            state: Arc::new(Mutex::new(WatchState::default())),
        }
    }

    /// Rebuilds the watched file map from all current Knowledge artifacts.
    pub async fn sync(&self) -> Result<usize, LearningError> {
        let artifacts = self.store.list()?;
        let mut desired: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut total = 0usize;

        for artifact in artifacts {
            for source_ref in artifact.source_refs.unwrap_or_default() {
                let inserted = desired
                    .entry(source_ref.repo)
                    .or_default()
                    .insert(source_ref.path);

                if inserted {
                    total += 1;
                }
            }
        }

        let mut guard = self.state.lock().await;

        if guard.stopped {
            return Ok(0);
        }

        guard.watched_files = desired;
        Ok(total)
    }

    /// Runs one scan against project root git HEAD commits and marks stale artifacts.
    pub async fn scan_once(&self) -> Result<Vec<String>, LearningError> {
        if self.state.lock().await.stopped {
            return Ok(Vec::new());
        }

        let repos = capture_repositories(&self.roots).await;
        let stale_ids = mark_stale_artifacts(&self.store, &repos).await?;

        let mut guard = self.state.lock().await;
        guard.last_commits.clear();

        for repo in repos {
            if let Some(commit) = repo.commit {
                guard.last_commits.insert(repo.path, commit);
            }
        }

        Ok(stale_ids)
    }

    /// Returns a snapshot of currently watched repository paths and their cited files.
    pub async fn watched_files(&self) -> BTreeMap<String, BTreeSet<String>> {
        self.state.lock().await.watched_files.clone()
    }

    /// Stops future scans until `resume` is called.
    pub async fn stop(&self) {
        self.state.lock().await.stopped = true;
    }

    /// Re-enables scanning after a previous `stop`.
    pub async fn resume(&self) {
        self.state.lock().await.stopped = false;
    }
}
