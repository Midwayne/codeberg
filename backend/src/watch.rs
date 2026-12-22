use super::*;
use notify::{RecursiveMode, Watcher};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, RwLock,
    },
    time::Duration,
};

#[derive(Default)]
struct Status {
    ready: AtomicBool,
    busy: AtomicBool,
    failed: AtomicBool,
}

pub struct LiveIndex {
    pub snapshot: Arc<RwLock<Arc<index::Index>>>,
    status: Arc<Status>,
    pub vectors: bool,
    _watcher: notify::RecommendedWatcher,
}

impl LiveIndex {
    pub fn ready(&self) -> bool {
        self.status.ready.load(Ordering::Acquire)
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
        background: bool,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|e| e.kind.is_access()) {
                    return;
                }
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
        let snapshot = Arc::new(RwLock::new(Arc::new(index::Index::default())));
        let current = snapshot.clone();
        let state = status.clone();
        let (done, wait) = mpsc::channel();
        std::thread::Builder::new()
            .name("codeberg-watch".into())
            .spawn(move || {
                let mut first = true;
                loop {
                    state.busy.store(true, Ordering::Release);
                    let result = if state.ready.load(Ordering::Acquire) {
                        let previous = current.read().unwrap().clone();
                        previous.refresh(&repos)
                    } else {
                        initialize(&repos, config.clone())
                    };
                    match result {
                        Ok(index) => {
                            *current.write().unwrap() = Arc::new(index);
                            state.ready.store(true, Ordering::Release);
                            state.failed.store(false, Ordering::Release);
                            state.busy.store(false, Ordering::Release);
                            if first {
                                let _ = done.send(Ok(()));
                            }
                        }
                        Err(err) => {
                            state.failed.store(true, Ordering::Release);
                            state.busy.store(false, Ordering::Release);
                            eprintln!("Index update failed: {err}");
                            if first {
                                let _ = done.send(Err(err));
                            }
                        }
                    }
                    first = false;
                    loop {
                        match rx.recv_timeout(Duration::from_secs(1)) {
                            Ok(()) => break,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => {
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

fn initialize(repos: &[Repo], config: Option<WorkerConfig>) -> std::io::Result<index::Index> {
    let mut initial = index::Index::default();
    if let Some(c) = config {
        initial.worker = Some(Arc::new(std::sync::Mutex::new(worker::Worker::start(c)?)));
    }
    initial.refresh(repos)
}
