use crate::worker::Worker;
use std::io;
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

enum State {
    Cold,
    Starting(JoinHandle<io::Result<Worker>>),
    Ready(Box<Worker>),
    Failed(io::ErrorKind),
}

/// One demo isolation boundary. The supervisor owns startup even if a waiter leaves.
pub struct Supervisor {
    node: PathBuf,
    bundle: PathBuf,
    home: PathBuf,
    state: Mutex<State>,
    retries_left: u8,
}

impl Supervisor {
    pub fn new(node: &Path, bundle: &Path, home: &Path) -> Self {
        Self {
            node: node.to_owned(),
            bundle: bundle.to_owned(),
            home: home.to_owned(),
            state: Mutex::new(State::Cold),
            retries_left: 1,
        }
    }

    fn launch(&self) -> JoinHandle<io::Result<Worker>> {
        let node = self.node.clone();
        let bundle = self.bundle.clone();
        let home = self.home.clone();

        tokio::spawn(async move { Worker::start(&node, &bundle, &home).await })
    }

    pub async fn start(&self) -> io::Result<u32> {
        let mut state = self.state.lock().await;

        if matches!(*state, State::Cold) {
            *state = State::Starting(self.launch());
        }

        // Await by reference. Dropping this future leaves the handle in the slot.
        if let State::Starting(task) = &mut *state {
            *state = match task.await {
                Ok(Ok(worker)) => State::Ready(Box::new(worker)),
                Ok(Err(error)) => State::Failed(error.kind()),
                Err(_) => State::Failed(io::ErrorKind::Other),
            };
        }

        match &*state {
            State::Ready(worker) => worker.pid(),
            State::Failed(kind) => Err(io::Error::new(*kind, "execution startup failed")),
            State::Cold | State::Starting(_) => unreachable!("startup settled under lock"),
        }
    }

    /// Only the owner can authorize a new attempt after every waiter returns.
    pub fn retry_failed_start(&mut self) -> bool {
        let state = self.state.get_mut();
        if self.retries_left == 0 || !matches!(state, State::Failed(_)) {
            return false;
        }

        self.retries_left -= 1;
        *state = State::Cold;
        true
    }

    pub async fn into_worker(self) -> io::Result<Worker> {
        match self.state.into_inner() {
            State::Ready(worker) => Ok(*worker),
            State::Starting(task) => task.await.map_err(io::Error::other)?,
            State::Cold | State::Failed(_) => Err(io::Error::other("execution unavailable")),
        }
    }
}
