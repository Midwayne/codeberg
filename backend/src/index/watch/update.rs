//! Refresh the index on notifications, periodic rescans and retries.
//!
//! Each update publishes the parsed snapshot first, so outlines, symbols and
//! the graph stay current even when embedding or a remote vector store fails.

use super::{subscribe::Watch, Pending, SharedIndex, Status};
use crate::embeddings::{Worker, WorkerConfig};
use crate::index::{vectors::Namespace, Index};
use crate::sync::{lock, read, write};
use crate::workspace::Repo;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{atomic::Ordering, mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant};

// Let a burst of writes settle before indexing it.
const SETTLE: Duration = Duration::from_millis(100);

pub(super) struct Updater {
    pub repos: Vec<Repo>,
    pub config: Option<WorkerConfig>,
    pub parsed_path: Option<PathBuf>,
    pub pending: Pending,
    pub snapshot: SharedIndex,
    pub status: Arc<Status>,
    pub watch: Weak<Watch>,
}

fn millis(name: &str, default: u64) -> Duration {
    Duration::from_millis(crate::settings::number(name, default).max(1))
}

/// A full walk catches anything the watcher missed (`CBERG_RESCAN_MS`).
fn rescan_interval() -> Duration {
    millis("CBERG_RESCAN_MS", 60_000)
}

/// How often an idle indexer wakes for housekeeping (`CBERG_POLL_MS`).
fn idle_tick() -> Duration {
    millis("CBERG_POLL_MS", 1_000)
}

impl Updater {
    pub(super) fn run(self, events: mpsc::Receiver<()>, done: mpsc::Sender<io::Result<()>>) {
        let rescan = rescan_interval();
        let mut retry = Duration::from_secs(1);
        let mut first = Some(done);
        let mut everything = true;

        loop {
            self.status.busy.store(true, Ordering::Release);

            // A panic must not silently end live updates; treat it as a failure.
            let result = catch_unwind(AssertUnwindSafe(|| {
                self.refresh(first.is_some(), everything)
            }))
            .unwrap_or_else(|_| Err(io::Error::other("index update panicked")));
            let failed = result.is_err();

            if let Err(error) = &result {
                lock(&self.pending).invalidate();
                eprintln!("Index update failed: {error}");
            }

            read(&self.snapshot).progress.clear();
            self.status.failed.store(failed, Ordering::Release);
            self.status.busy.store(false, Ordering::Release);

            if let Some(sender) = first.take() {
                let _ = sender.send(result);
            }

            let delay = if failed { retry } else { rescan };
            retry = if failed {
                (retry * 2).min(Duration::from_secs(60))
            } else {
                Duration::from_secs(1)
            };

            match self.wait_for_update(&events, delay) {
                Some(timed_out) => everything = timed_out,
                None => return,
            }
        }
    }

    fn refresh(&self, first: bool, everything: bool) -> io::Result<()> {
        let mut changes = std::mem::take(&mut *lock(&self.pending));
        changes.rescan |= everything;
        self.watch_new_directories(&changes);

        let previous = read(&self.snapshot).clone();
        let mut next = previous.scan(&self.repos, &changes, self.parsed_path.as_deref(), first)?;

        // Serve outlines, symbols and the graph before embedding.
        self.publish(next.clone());
        self.status.parsed.store(true, Ordering::Release);

        if let (None, Some(config)) = (&next.worker, &self.config) {
            next.worker = Some(Arc::new(Mutex::new(Worker::start(config.clone())?)));
        }

        next.embed()?;
        let namespace = Namespace::new(self.parsed_path.as_deref(), &self.repos);
        next.publish_vectors(&previous, &namespace)?;

        self.publish(next);
        self.status.ready.store(true, Ordering::Release);

        Ok(())
    }

    fn publish(&self, next: Index) {
        *write(&self.snapshot) = Arc::new(next);
    }

    /// inotify does not follow new directories by itself.
    fn watch_new_directories(&self, changes: &super::Changes) {
        let Some(watch) = self.watch.upgrade().filter(|watch| watch.per_directory()) else {
            return;
        };

        if changes.rescan {
            for repo in &self.repos {
                watch.add(&repo.root, &self.repos);
            }
            return;
        }

        for path in changes.paths().filter(|path| path.is_dir()) {
            watch.add(path, &self.repos);
        }
    }

    /// `Some(true)` when the rescan interval passed, `Some(false)` on an event,
    /// and `None` once the project has closed.
    fn wait_for_update(&self, events: &mpsc::Receiver<()>, delay: Duration) -> Option<bool> {
        let started = Instant::now();
        let tick = idle_tick();

        let timed_out = loop {
            let remaining = delay.saturating_sub(started.elapsed());

            match events.recv_timeout(tick.min(remaining)) {
                Ok(()) => break false,
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(mpsc::RecvTimeoutError::Timeout) if started.elapsed() >= delay => break true,
                Err(mpsc::RecvTimeoutError::Timeout) => self.unload_idle(),
            }
        };

        // Coalesce a burst of writes. The pending set retains every changed path.
        std::thread::sleep(SETTLE);
        match events.try_recv() {
            Err(mpsc::TryRecvError::Disconnected) => None,
            _ => Some(timed_out),
        }
    }

    fn unload_idle(&self) {
        if let Some(worker) = &read(&self.snapshot).worker {
            if let Ok(mut worker) = worker.try_lock() {
                worker.unload_idle();
            }
        }
    }
}
