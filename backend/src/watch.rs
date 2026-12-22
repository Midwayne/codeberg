use super::*;
use notify::{RecursiveMode, Watcher};
use std::{
    sync::{mpsc, RwLock},
    time::Duration,
};

pub struct LiveIndex {
    pub snapshot: Arc<RwLock<index::Index>>,
    _watcher: notify::RecommendedWatcher,
}

impl LiveIndex {
    pub fn new(repos: &[Repo], config: Option<WorkerConfig>) -> std::io::Result<Self> {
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
        let mut initial = index::Index::default();
        if let Some(config) = config {
            initial.worker = Some(Arc::new(std::sync::Mutex::new(worker::Worker::start(
                config,
            )?)))
        }
        let snapshot = Arc::new(RwLock::new(initial.refresh(&repos)?));
        let current = snapshot.clone();
        std::thread::Builder::new()
            .name("codeberg-watch".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    std::thread::sleep(Duration::from_millis(100));
                    let _ = rx.try_recv();
                    let next = current.read().unwrap().refresh(&repos);
                    match next {
                        Ok(index) => *current.write().unwrap() = index,
                        Err(e) => eprintln!("Cannot refresh index: {e}"),
                    }
                }
            })?;
        Ok(Self {
            snapshot,
            _watcher: watcher,
        })
    }
}
