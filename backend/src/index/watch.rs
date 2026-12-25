//! Watch source trees and share immutable snapshots with request handlers.

mod update;

use crate::embeddings::WorkerConfig;
use crate::index::Index;
use crate::workspace::Repo;
use notify::{RecursiveMode, Watcher};
use std::io;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex, RwLock, RwLockReadGuard,
};

// Coalesce wakeups without dropping paths. Overflow or a watcher error
// invalidates the metadata shortcut for one scan.
#[derive(Default)]
pub(super) struct Changes {
    paths: std::collections::HashSet<PathBuf>,
    all: bool,
}

impl Changes {
    fn record(&mut self, event: notify::Result<notify::Event>) {
        match event {
            Ok(e)
                if !e.need_rescan()
                    && !e.paths.is_empty()
                    && self.paths.len() + e.paths.len() <= 4096 =>
            {
                self.paths.extend(e.paths)
            }
            _ => self.all = true,
        }
    }

    pub(super) fn includes(&self, path: &std::path::Path) -> bool {
        self.all || (!self.paths.is_empty() && path.ancestors().any(|p| self.paths.contains(p)))
    }
}

#[derive(Default)]
struct Status {
    ready: AtomicBool,
    parsed: AtomicBool,
    busy: AtomicBool,
    failed: AtomicBool,
}

type SharedIndex = Arc<RwLock<Arc<Index>>>;
type Pending = Arc<Mutex<Changes>>;

pub struct LiveIndex {
    snapshot: SharedIndex,
    status: Arc<Status>,
    pub vectors: bool,
    _watcher: notify::RecommendedWatcher,
}

impl LiveIndex {
    pub fn ready(&self) -> bool {
        self.status.ready.load(Ordering::Acquire)
    }

    pub fn parsed(&self) -> bool {
        self.status.parsed.load(Ordering::Acquire)
    }

    pub fn indexing(&self) -> bool {
        self.status.busy.load(Ordering::Acquire)
    }

    pub fn failed(&self) -> bool {
        self.status.failed.load(Ordering::Acquire)
    }

    pub(crate) fn snapshot(&self) -> RwLockReadGuard<'_, Arc<Index>> {
        self.snapshot.read().unwrap()
    }

    pub fn new(
        repos: &[Repo],
        config: Option<WorkerConfig>,
        parsed_path: Option<PathBuf>,
    ) -> io::Result<Self> {
        let background = parsed_path.is_some();
        let vectors = config.is_some();
        let pending = Pending::default();
        let (signal, events) = mpsc::sync_channel(1);
        let watcher = subscribe(repos, pending.clone(), signal)?;

        let status = Arc::new(Status::default());
        status.busy.store(true, Ordering::Release);
        let snapshot = SharedIndex::default();

        let updater = update::Updater {
            repos: repos.to_owned(),
            config,
            parsed_path,
            pending,
            snapshot: snapshot.clone(),
            status: status.clone(),
        };

        let (done, wait) = mpsc::channel();
        std::thread::Builder::new()
            .name("codeberg-watch".into())
            .spawn(move || updater.run(events, done))?;

        if !background {
            wait.recv().map_err(io::Error::other)??;
        }

        Ok(Self {
            snapshot,
            status,
            vectors,
            _watcher: watcher,
        })
    }
}

fn subscribe(
    repos: &[Repo],
    pending: Pending,
    signal: mpsc::SyncSender<()>,
) -> io::Result<notify::RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event
            .as_ref()
            .is_ok_and(|event| event.kind.is_access() && !event.need_rescan())
        {
            return;
        }

        pending.lock().unwrap().record(event);
        let _ = signal.try_send(());
    })
    .map_err(io::Error::other)?;

    for repo in repos {
        watcher
            .watch(&repo.root, RecursiveMode::Recursive)
            .map_err(io::Error::other)?;
    }

    Ok(watcher)
}

impl Drop for LiveIndex {
    fn drop(&mut self) {
        // Serialize cancellation with cache writes and remote publication.
        let stopped = self.snapshot().stopped.clone();
        *stopped.lock().unwrap() = true;
    }
}

#[cfg(test)]
mod tests;
