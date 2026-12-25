//! Refresh the index on notifications, periodic polls and retries.

use super::{Pending, SharedIndex, Status};
use crate::embeddings::WorkerConfig;
use crate::workspace::Repo;
use std::io;
use std::path::PathBuf;
use std::sync::{atomic::Ordering, mpsc, Arc};
use std::time::{Duration, Instant};

pub(super) struct Updater {
    pub repos: Vec<Repo>,
    pub config: Option<WorkerConfig>,
    pub parsed_path: Option<PathBuf>,
    pub pending: Pending,
    pub snapshot: SharedIndex,
    pub status: Arc<Status>,
}

fn poll_interval() -> Duration {
    let millis = std::env::var("CBERG_POLL_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|&value| value > 0)
        .unwrap_or(60_000);

    Duration::from_millis(millis)
}

impl Updater {
    pub(super) fn run(self, events: mpsc::Receiver<()>, done: mpsc::Sender<io::Result<()>>) {
        let poll = poll_interval();
        let mut retry = Duration::from_secs(1);
        let mut first = Some(done);

        loop {
            self.status.busy.store(true, Ordering::Release);
            let result = self.refresh(first.is_some());
            let failed = result.is_err();

            if let Err(error) = &result {
                self.pending.lock().unwrap().all = true;
                eprintln!("Index update failed: {error}");
            }

            self.status.failed.store(failed, Ordering::Release);
            self.status.busy.store(false, Ordering::Release);

            if let Some(sender) = first.take() {
                let _ = sender.send(result);
            }

            let delay = if failed { retry } else { poll };
            retry = if failed {
                (retry * 2).min(Duration::from_secs(60))
            } else {
                Duration::from_secs(1)
            };

            if !self.wait_for_update(&events, delay) {
                return;
            }
        }
    }

    fn refresh(&self, first: bool) -> io::Result<()> {
        let changes = std::mem::take(&mut *self.pending.lock().unwrap());
        let previous = self.snapshot.read().unwrap().clone();
        let mut next =
            previous.refresh_changed(&self.repos, &changes, self.parsed_path.as_deref(), first)?;
        drop(previous);

        // Serve outlines and symbols while the first embedding batch is loading.
        if !self.status.ready.load(Ordering::Acquire) {
            *self.snapshot.write().unwrap() = Arc::new(next.clone());
            self.status.parsed.store(true, Ordering::Release);

            if let Some(config) = &self.config {
                next = next.embed_initial(&self.repos, config.clone())?;
            }
        }

        *self.snapshot.write().unwrap() = Arc::new(next);
        self.status.ready.store(true, Ordering::Release);

        Ok(())
    }

    fn wait_for_update(&self, events: &mpsc::Receiver<()>, delay: Duration) -> bool {
        let started = Instant::now();

        loop {
            let remaining = delay.saturating_sub(started.elapsed());

            match events.recv_timeout(Duration::from_secs(1).min(remaining)) {
                Ok(()) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
                Err(mpsc::RecvTimeoutError::Timeout) if started.elapsed() >= delay => break,
                Err(mpsc::RecvTimeoutError::Timeout) => self.unload_idle(),
            }
        }

        // Coalesce a burst of writes. The pending set retains every changed path.
        std::thread::sleep(Duration::from_millis(100));
        !matches!(events.try_recv(), Err(mpsc::TryRecvError::Disconnected))
    }

    fn unload_idle(&self) {
        if let Some(worker) = &self.snapshot.read().unwrap().worker {
            if let Ok(mut worker) = worker.try_lock() {
                worker.unload_idle();
            }
        }
    }
}
