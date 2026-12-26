//! File-system subscriptions. Bulky or ignored directories (`.git`,
//! `node_modules`, `target`) are never watched, a directory that cannot be
//! watched is logged and left to the periodic rescan, and events that touch
//! only ignored directories or files the index never reads (build outputs,
//! logs, lock files) never wake the indexer.

use super::super::parsing::Input;
use super::super::refresh::ignored;
use crate::sync::lock;
use crate::workspace::{walk, Repo, Walk};
use notify::event::{ModifyKind, RemoveKind};
use notify::{EventKind, RecursiveMode, Watcher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

// inotify needs one watch per directory, so Linux adds them individually and
// skips ignored trees. Other platforms watch a root recursively at no cost.
const PER_DIRECTORY: bool = cfg!(any(target_os = "linux", target_os = "android"));

pub(super) struct Watch {
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    incomplete: AtomicBool,
}

impl Watch {
    pub(super) fn start(
        repos: &[Repo],
        handler: impl Fn(notify::Result<notify::Event>) + Send + 'static,
    ) -> Self {
        let roots = repos.to_owned();
        let filtered = move |event: notify::Result<notify::Event>| {
            if let Some(event) = relevant(event, &roots) {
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
            incomplete: AtomicBool::new(false),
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
                self.subscribe(watcher, dir, RecursiveMode::Recursive);
            }
            return;
        }

        for entry in walk(dir, repos, Walk::Index) {
            let Ok(entry) = entry else {
                self.incomplete.store(true, Ordering::Relaxed);
                continue;
            };

            if entry.file_type().is_some_and(|kind| kind.is_dir()) {
                self.subscribe(watcher, entry.path(), RecursiveMode::NonRecursive);
            }
        }
    }

    fn subscribe(&self, watcher: &mut notify::RecommendedWatcher, dir: &Path, mode: RecursiveMode) {
        if let Err(error) = watcher.watch(dir, mode) {
            self.incomplete.store(true, Ordering::Relaxed);
            eprintln!("Not watching {}: {error}", dir.display());
        }
    }

    /// Use the short fallback if any directory lacks coverage.
    pub(super) fn recheck(&self, repos: &[Repo]) {
        if PER_DIRECTORY || self.incomplete.load(Ordering::Relaxed) {
            self.incomplete.store(false, Ordering::Relaxed);
            for repo in repos {
                self.add(&repo.root, repos);
            }
        }
    }

    pub(super) fn active(&self) -> bool {
        lock(&self.watcher).is_some() && !self.incomplete.load(Ordering::Relaxed)
    }

    pub(super) fn per_directory(&self) -> bool {
        PER_DIRECTORY
    }
}

/// Errors and overflow always pass through. An ordinary event keeps only
/// the paths indexing could read, and is dropped when none remain or when it
/// is only a read.
pub(super) fn relevant(
    event: notify::Result<notify::Event>,
    repos: &[Repo],
) -> Option<notify::Result<notify::Event>> {
    let Ok(mut event) = event else {
        return Some(event);
    };

    if event.need_rescan() || event.paths.is_empty() {
        return Some(Ok(event));
    }

    if event.kind.is_access() {
        return None;
    }

    // A removed directory can have an extension. Rename events often
    // carry no file type, and the old path is already gone.
    let may_remove_tree = matches!(
        event.kind,
        EventKind::Remove(RemoveKind::Folder | RemoveKind::Any | RemoveKind::Other)
            | EventKind::Modify(ModifyKind::Name(_))
    );
    event
        .paths
        .retain(|path| indexable(repos, path, may_remove_tree));

    (!event.paths.is_empty()).then_some(Ok(event))
}

/// A source file or a directory that may have contained sources.
fn indexable(repos: &[Repo], path: &Path, may_remove_tree: bool) -> bool {
    if ignored(repos, path) {
        return false;
    }

    Input::for_path(path).is_some()
        || path.is_dir()
        || ((may_remove_tree || path.extension().is_none()) && !path.exists())
}
