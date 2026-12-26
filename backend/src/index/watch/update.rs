//! Refresh the index on notifications, periodic rescans and retries.
//!
//! Each update publishes the parsed snapshot first, so outlines, symbols and
//! the graph stay current even when embedding or a remote vector store fails.

use super::{persist::Persist, subscribe::Watch, Pending, SharedIndex, Status};
use crate::embeddings::{Embedder, WorkerConfig};
use crate::index::{snapshot::Saved, threads, vectors::Namespace, Index};
use crate::sync::{lock, read, write};
use crate::workspace::Repo;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{atomic::Ordering, mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant};

// A burst of writes (a save, a checkout) is indexed once it has been quiet
// this long, or once it has lasted `MAX_SETTLE`, whichever comes first.
const QUIET: Duration = Duration::from_millis(100);
const MAX_SETTLE: Duration = Duration::from_secs(2);

pub(super) struct Updater {
    pub repos: Vec<Repo>,
    pub config: Option<WorkerConfig>,
    pub parsed_path: Option<PathBuf>,
    pub pending: Pending,
    pub snapshot: SharedIndex,
    pub status: Arc<Status>,
    pub watch: Weak<Watch>,
    pub persist: Mutex<Persist>,
}

fn millis(name: &str, default: u64) -> Duration {
    Duration::from_millis(crate::settings::number(name, default).max(1))
}

/// A full walk catches anything the watcher missed (`CBERG_RESCAN_MS`).
/// Overflow and watcher errors rescan at once, so a working watcher needs
/// this only rarely; without one it is the only way to see changes.
fn rescan_interval(watching: bool) -> Duration {
    let default = if watching { 600_000 } else { 60_000 };

    millis("CBERG_RESCAN_MS", default)
}

/// How often an idle indexer wakes for housekeeping (`CBERG_POLL_MS`).
fn idle_tick() -> Duration {
    millis("CBERG_POLL_MS", 1_000)
}

impl Updater {
    pub(super) fn run(self, events: mpsc::Receiver<()>, done: mpsc::Sender<io::Result<()>>) {
        let mut last_scan = Instant::now();
        let mut retry = Duration::from_secs(1);
        let mut first = Some(done);
        let mut everything = true;

        loop {
            self.status.busy.store(true, Ordering::Release);

            // A panic must not silently end live updates; treat it as a failure.
            let cold = first.is_some();
            let result = catch_unwind(AssertUnwindSafe(|| {
                threads::run(cold, || self.refresh(cold, everything))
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

            // Frequent scoped edits must not keep postponing fallback scans.
            if everything && !failed {
                last_scan = Instant::now();
            }
            let rescan = rescan_interval(self.watching());
            let delay = if failed {
                retry
            } else {
                rescan.saturating_sub(last_scan.elapsed())
            };
            retry = if failed {
                (retry * 2).min(Duration::from_secs(60))
            } else {
                Duration::from_secs(1)
            };

            match self.wait_for_update(&events, delay) {
                Some(timed_out) => everything = timed_out || last_scan.elapsed() >= rescan,
                None => return,
            }
        }
    }

    fn refresh(&self, first: bool, everything: bool) -> io::Result<()> {
        let mut changes = std::mem::take(&mut *lock(&self.pending));
        changes.rescan |= everything;
        self.watch_new_directories(&changes);

        let saved = if first {
            lock(&self.persist).load()
        } else {
            Saved::default()
        };

        let previous = read(&self.snapshot).clone();
        let (mut next, changed) = previous.scan_with(&self.repos, &changes, saved)?;

        // Serve outlines, symbols and the graph before embedding. Both
        // publications share the lookups prepared here.
        self.publish(next.clone());
        self.status.parsed.store(true, Ordering::Release);
        next.prepare_like(&previous);

        if changed {
            lock(&self.persist).changed();
        }

        if let (None, Some(config)) = (&next.worker, &self.config) {
            next.worker = Some(Arc::new(Embedder::start(config.clone())?));
        }

        next.embed()?;
        let namespace = Namespace::new(self.parsed_path.as_deref(), &self.repos);
        next.publish_vectors(&previous, &namespace)?;

        let published = self.publish(next);
        self.status.ready.store(true, Ordering::Release);
        lock(&self.persist).save_due(&published);

        Ok(())
    }

    fn publish(&self, next: Index) -> Arc<Index> {
        let next = Arc::new(next);
        *write(&self.snapshot) = next.clone();

        next
    }

    fn watching(&self) -> bool {
        self.watch.upgrade().is_some_and(|watch| watch.active())
    }

    /// inotify does not follow new directories by itself.
    fn watch_new_directories(&self, changes: &super::Changes) {
        let Some(watch) = self.watch.upgrade() else {
            return;
        };

        if changes.rescan {
            watch.recheck(&self.repos);
            return;
        }

        if !watch.per_directory() {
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
                Err(mpsc::RecvTimeoutError::Timeout) => self.housekeeping(),
            }
        };

        settle(events).then_some(timed_out)
    }

    /// Idle work: release an unused model and save a deferred snapshot.
    fn housekeeping(&self) {
        let snapshot = read(&self.snapshot).clone();

        if let Some(embedder) = &snapshot.worker {
            embedder.unload_idle();
        }

        lock(&self.persist).save_due(&snapshot);
    }
}

/// Wait until writes pause, so one burst becomes one refresh. The pending set
/// retains every changed path meanwhile. `false` once the project has closed.
pub(super) fn settle(events: &mpsc::Receiver<()>) -> bool {
    let started = Instant::now();

    loop {
        let remaining = MAX_SETTLE.saturating_sub(started.elapsed());

        match events.recv_timeout(QUIET.min(remaining)) {
            Ok(()) if !remaining.is_zero() => continue,
            Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => return true,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}
