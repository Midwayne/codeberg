//! File-system subscriptions. Bulky or ignored directories (`.git`,
//! `node_modules`, `target`) are never watched, a directory that cannot be
//! watched is logged and left to the periodic rescan, and events inside
//! ignored directories never wake the indexer.

use super::super::refresh::ignored;
use crate::sync::lock;
use crate::workspace::{walk, Repo, Walk};
use notify::{RecursiveMode, Watcher};
use std::path::Path;
use std::sync::Mutex;

// inotify needs one watch per directory, so Linux adds them individually and
// skips ignored trees. Other platforms watch a root recursively at no cost.
const PER_DIRECTORY: bool = cfg!(any(target_os = "linux", target_os = "android"));

pub(super) struct Watch {
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

impl Watch {
    pub(super) fn start(
        repos: &[Repo],
        handler: impl Fn(notify::Result<notify::Event>) + Send + 'static,
    ) -> Self {
        let roots = repos.to_owned();
        let filtered = move |event: notify::Result<notify::Event>| {
            if relevant(&event, &roots) {
                handler(event);
            }
        };

        let watcher = notify::recommended_watcher(filtered)
            .map_err(|error| {
                eprintln!("File watching unavailable; using periodic rescans: {error}")
            })
            .ok();

        let watch = Self {
            watcher: Mutex::new(watcher),
        };

        for repo in repos {
            watch.add(&repo.root, repos);
        }

        watch
    }

    /// Watch a new or existing directory tree, skipping ignored directories.
    pub(super) fn add(&self, dir: &Path, repos: &[Repo]) {
        let mut guard = lock(&self.watcher);
        let Some(watcher) = guard.as_mut() else {
            return;
        };

        if !PER_DIRECTORY {
            if repos.iter().any(|repo| repo.root == dir) {
                subscribe(watcher, dir, RecursiveMode::Recursive);
            }
            return;
        }

        for entry in walk(dir, repos, Walk::Index).flatten() {
            if entry.file_type().is_some_and(|kind| kind.is_dir()) {
                subscribe(watcher, entry.path(), RecursiveMode::NonRecursive);
            }
        }
    }

    pub(super) fn per_directory(&self) -> bool {
        PER_DIRECTORY
    }
}

fn subscribe(watcher: &mut notify::RecommendedWatcher, dir: &Path, mode: RecursiveMode) {
    if let Err(error) = watcher.watch(dir, mode) {
        eprintln!("Not watching {}: {error}", dir.display());
    }
}

/// Errors and overflow always matter; ordinary events matter unless every
/// path is inside an ignored directory or is only a read.
fn relevant(event: &notify::Result<notify::Event>, repos: &[Repo]) -> bool {
    let Ok(event) = event else {
        return true;
    };

    if event.need_rescan() || event.paths.is_empty() {
        return true;
    }

    !event.kind.is_access() && event.paths.iter().any(|path| !ignored(repos, path))
}
