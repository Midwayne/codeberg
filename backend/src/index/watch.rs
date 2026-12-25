use crate::embeddings::WorkerConfig;
use crate::index::Index;
use crate::workspace::Repo;
use notify::{RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::Arc;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, RwLock,
    },
    time::Duration,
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

pub struct LiveIndex {
    pub snapshot: Arc<RwLock<Arc<Index>>>,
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

    pub fn new(
        repos: &[Repo],
        config: Option<WorkerConfig>,
        parsed_path: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        let background = parsed_path.is_some();
        let (tx, rx) = mpsc::sync_channel(1);
        let pending = Arc::new(std::sync::Mutex::new(Changes::default()));
        let events = pending.clone();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event
                    .as_ref()
                    .is_ok_and(|e| e.kind.is_access() && !e.need_rescan())
                {
                    return;
                }
                events.lock().unwrap().record(event);
                let _ = tx.try_send(());
            })
            .map_err(std::io::Error::other)?;
        for r in repos {
            watcher
                .watch(&r.root, RecursiveMode::Recursive)
                .map_err(std::io::Error::other)?;
        }

        let repos = repos.to_owned();
        let vectors = config.is_some();
        let status = Arc::new(Status::default());
        status.busy.store(true, Ordering::Release);
        let snapshot = Arc::new(RwLock::new(Arc::new(Index::default())));
        let current = snapshot.clone();
        let state = status.clone();
        let (done, wait) = mpsc::channel();
        std::thread::Builder::new()
            .name("codeberg-watch".into())
            .spawn(move || {
                let mut first = true;
                let mut retry = 1;
                let interval = std::env::var("CBERG_POLL_MS")
                    .ok()
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|v| *v > 0)
                    .unwrap_or(60000);
                let poll = Duration::from_millis(interval);
                loop {
                    state.busy.store(true, Ordering::Release);
                    let changes = std::mem::take(&mut *pending.lock().unwrap());
                    let previous = current.read().unwrap().clone();
                    let refreshed =
                        previous.refresh_changed(&repos, &changes, parsed_path.as_deref(), first);
                    drop(previous);

                    let result = if state.ready.load(Ordering::Acquire) {
                        refreshed
                    } else {
                        refreshed.and_then(|parsed| {
                            *current.write().unwrap() = Arc::new(parsed.clone());
                            state.parsed.store(true, Ordering::Release);
                            if let Some(cfg) = config.clone() {
                                parsed.embed_initial(&repos, cfg)
                            } else {
                                Ok(parsed)
                            }
                        })
                    };
                    match result {
                        Ok(index) => {
                            retry = 1;
                            *current.write().unwrap() = Arc::new(index);
                            state.ready.store(true, Ordering::Release);
                            state.failed.store(false, Ordering::Release);
                            state.busy.store(false, Ordering::Release);
                            if first {
                                let _ = done.send(Ok(()));
                            }
                        }
                        Err(err) => {
                            pending.lock().unwrap().all = true;
                            state.failed.store(true, Ordering::Release);
                            state.busy.store(false, Ordering::Release);
                            eprintln!("Index update failed: {err}");
                            if first {
                                let _ = done.send(Err(err));
                            }
                        }
                    }
                    first = false;
                    let delay = if state.failed.load(Ordering::Acquire) {
                        let pause = Duration::from_secs(retry);
                        retry = (retry * 2).min(60);
                        pause
                    } else {
                        poll
                    };
                    let started = std::time::Instant::now();
                    loop {
                        match rx.recv_timeout(
                            Duration::from_secs(1).min(delay.saturating_sub(started.elapsed())),
                        ) {
                            Ok(()) => break,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                if started.elapsed() >= delay {
                                    break;
                                }
                                if let Some(worker) = &current.read().unwrap().worker {
                                    if let Ok(mut worker) = worker.try_lock() {
                                        worker.unload_idle()
                                    }
                                }
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100));
                    if matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                        return;
                    }
                }
            })?;
        if !background {
            wait.recv().map_err(std::io::Error::other)??
        }
        Ok(Self {
            snapshot,
            status,
            vectors,
            _watcher: watcher,
        })
    }
}

impl Drop for LiveIndex {
    fn drop(&mut self) {
        // Serialize cancellation with cache writes and remote publication.
        let stopped = self.snapshot.read().unwrap().stopped.clone();
        *stopped.lock().unwrap() = true;
    }
}
