//! Watch source trees and share immutable snapshots with request handlers.

mod persist;
mod subscribe;
mod update;

use crate::embeddings::WorkerConfig;
use crate::index::Index;
use crate::sync::{lock, read};
use crate::workspace::Repo;
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex, RwLock,
};

const MAX_PENDING_PATHS: usize = 4096;

// Coalesce wakeups without dropping paths. Overflow or a watcher error walks
// every root and invalidates the metadata shortcut for one scan.
#[derive(Default)]
pub(super) struct Changes {
    paths: HashSet<PathBuf>,
    rescan: bool,
    distrust: bool,
}

impl Changes {
    /// Walk every root, trusting unchanged timestamps and sizes.
    pub(super) fn everything() -> Self {
        Self {
            rescan: true,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(super) fn of(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            paths: paths.into_iter().collect(),
            ..Self::default()
        }
    }

    fn record(&mut self, event: notify::Result<notify::Event>) {
        match event {
            Ok(e)
                if !e.need_rescan()
                    && !e.paths.is_empty()
                    && self.paths.len() + e.paths.len() <= MAX_PENDING_PATHS =>
            {
                self.paths.extend(e.paths)
            }
            _ => self.invalidate(),
        }
    }

    fn invalidate(&mut self) {
        self.rescan = true;
        self.distrust = true;
    }

    pub(super) fn everything_changed(&self) -> bool {
        self.rescan
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &Path> {
        self.paths.iter().map(PathBuf::as_path)
    }

    pub(super) fn includes(&self, path: &Path) -> bool {
        self.distrust
            || (!self.paths.is_empty() && path.ancestors().any(|p| self.paths.contains(p)))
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
    // The updater stops once the watcher and this sender are both gone.
    _watch: Arc<subscribe::Watch>,
    _alive: mpsc::SyncSender<()>,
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

    /// The current phase and counts while indexing, for `/health`.
    pub fn progress(&self) -> Option<serde_json::Value> {
        self.indexing()
            .then(|| self.snapshot().progress.report())
            .flatten()
    }

    /// Activity resumed: reload an idle-unloaded model before it is needed.
    pub fn warm(&self) {
        if let Some(embedder) = &self.snapshot().worker {
            embedder.warm();
        }
    }

    /// The current snapshot. The lock is released before returning, so a
    /// long request never delays the publication of the next snapshot.
    pub(crate) fn snapshot(&self) -> Arc<Index> {
        read(&self.snapshot).clone()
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

        let recorder = pending.clone();
        let alive = signal.clone();
        let watch = Arc::new(subscribe::Watch::start(repos, move |event| {
            lock(&recorder).record(event);
            let _ = signal.try_send(());
        }));

        let status = Arc::new(Status::default());
        status.busy.store(true, Ordering::Release);
        let snapshot = SharedIndex::default();

        let persist = std::cell::RefCell::new(persist::Persist::new(parsed_path.clone(), repos));
        let updater = update::Updater {
            repos: repos.to_owned(),
            config,
            parsed_path,
            pending,
            snapshot: snapshot.clone(),
            status: status.clone(),
            watch: Arc::downgrade(&watch),
            persist,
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
            _watch: watch,
            _alive: alive,
        })
    }
}

impl Drop for LiveIndex {
    fn drop(&mut self) {
        // Waits only for a cache, snapshot or remote write already under way.
        self.snapshot().stopped.stop();
    }
}

#[cfg(test)]
mod tests;
