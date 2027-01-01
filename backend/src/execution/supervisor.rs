//! Lazy worker supervisor, bounded crash recovery, and race-safe turn admission.

use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

use tokio::sync::watch;

use super::idle::{
    release_turn_slot, spawn_startup, StartupResult, SupervisorInner, SupervisorState, WorkerState,
};
use super::worker::{TurnHandle, WorkerProcess};
use super::{ExecutionConfig, ExecutionError, TurnRequest};

/// Point-in-time snapshot of supervisor accounting and process status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupervisorSnapshot {
    pub worker_pid: Option<u32>,
    pub active_turns: usize,
    pub reclaimed_count: u64,
    pub crash_restarts: usize,
}

/// Manages one lazily started Node execution worker with race-safe idle reclamation.
#[derive(Clone)]
pub struct ExecutionSupervisor {
    inner: Arc<SupervisorInner>,
}

impl ExecutionSupervisor {
    pub fn new(config: ExecutionConfig) -> Self {
        Self {
            inner: Arc::new(SupervisorInner {
                config,
                state: StdMutex::new(SupervisorState {
                    worker: WorkerState::Cold,
                    active_turns: 0,
                    last_activity: Instant::now(),
                    idle_epoch: 0,
                    idle_task: None,
                    crash_restarts: 0,
                    reclaimed_count: 0,
                }),
            }),
        }
    }

    pub fn snapshot(&self) -> SupervisorSnapshot {
        let state = self.inner.state.lock().expect("supervisor state lock");
        let worker_pid = match &state.worker {
            WorkerState::Running(worker) if worker.is_alive() => Some(worker.pid()),
            _ => None,
        };

        SupervisorSnapshot {
            worker_pid,
            active_turns: state.active_turns,
            reclaimed_count: state.reclaimed_count,
            crash_restarts: state.crash_restarts,
        }
    }

    /// Admits a turn onto the active worker, lazily starting or waiting out an idle drain as needed.
    pub async fn start_turn(&self, request: TurnRequest) -> Result<TurnHandle, ExecutionError> {
        let worker = self.acquire_worker_slot().await?;
        let inner = Arc::clone(&self.inner);
        let on_finish: Box<dyn FnOnce() + Send> = Box::new(move || release_turn_slot(&inner));

        worker.admit_turn(request, on_finish)
    }

    pub async fn cancel_turn(&self, turn_id: u64) -> Result<(), ExecutionError> {
        let worker = {
            let state = self.inner.state.lock().expect("supervisor state lock");
            match &state.worker {
                WorkerState::Running(worker) if worker.is_alive() => Some(Arc::clone(worker)),
                _ => None,
            }
        };

        match worker {
            Some(worker) => worker.cancel_turn(turn_id),
            None => Ok(()),
        }
    }

    /// Permanently closes the supervisor and cleanly drains or terminates any live child process.
    pub async fn shutdown(&self) -> Result<(), ExecutionError> {
        enum Action {
            Done,
            ShutdownWorker(Arc<WorkerProcess>),
            WaitStartup(watch::Receiver<Option<StartupResult>>),
            WaitDrain(watch::Receiver<bool>),
        }

        let action = {
            let mut state = self.inner.state.lock().expect("supervisor state lock");

            if let Some(task) = state.idle_task.take() {
                task.abort();
            }

            match std::mem::replace(&mut state.worker, WorkerState::Closed) {
                WorkerState::Cold | WorkerState::Closed => Action::Done,
                WorkerState::Running(worker) => Action::ShutdownWorker(worker),
                WorkerState::Starting(rx) => Action::WaitStartup(rx),
                WorkerState::Draining(rx) => Action::WaitDrain(rx),
            }
        };

        match action {
            Action::Done => Ok(()),
            Action::ShutdownWorker(worker) => {
                worker
                    .graceful_shutdown(self.inner.config.shutdown_timeout)
                    .await
            }
            Action::WaitStartup(mut rx) => {
                let _ = rx.wait_for(|value| value.is_some()).await;
                Ok(())
            }
            Action::WaitDrain(mut rx) => {
                let _ = rx.wait_for(|done| *done).await;
                Ok(())
            }
        }
    }

    async fn acquire_worker_slot(&self) -> Result<Arc<WorkerProcess>, ExecutionError> {
        enum Step {
            Ready(Arc<WorkerProcess>),
            WaitStartup(watch::Receiver<Option<StartupResult>>),
            WaitDrain(watch::Receiver<bool>),
        }

        loop {
            let step = {
                let mut state = self.inner.state.lock().expect("supervisor state lock");

                if let WorkerState::Running(worker) = &state.worker {
                    if !worker.is_alive() {
                        state.worker = WorkerState::Cold;
                        state.crash_restarts += 1;

                        if let Some(task) = state.idle_task.take() {
                            task.abort();
                        }
                    }
                }

                let live = match &state.worker {
                    WorkerState::Running(worker) => Some(Arc::clone(worker)),
                    _ => None,
                };

                if let Some(worker) = live {
                    state.active_turns += 1;
                    state.idle_epoch += 1;
                    state.last_activity = Instant::now();

                    if let Some(task) = state.idle_task.take() {
                        task.abort();
                    }

                    Step::Ready(worker)
                } else {
                    match &state.worker {
                        WorkerState::Closed => return Err(ExecutionError::Closed),
                        WorkerState::Starting(rx) => Step::WaitStartup(rx.clone()),
                        WorkerState::Draining(rx) => Step::WaitDrain(rx.clone()),
                        WorkerState::Cold => {
                            if state.crash_restarts > self.inner.config.max_restarts {
                                return Err(ExecutionError::RestartLimitExceeded);
                            }

                            let (tx, rx) = watch::channel(None);
                            state.worker = WorkerState::Starting(rx.clone());
                            spawn_startup(Arc::clone(&self.inner), tx);

                            Step::WaitStartup(rx)
                        }
                        WorkerState::Running(_) => unreachable!("handled above"),
                    }
                }
            };

            match step {
                Step::Ready(worker) => return Ok(worker),
                Step::WaitStartup(mut rx) => {
                    let result = rx
                        .wait_for(|value| value.is_some())
                        .await
                        .ok()
                        .and_then(|guard| guard.clone())
                        .unwrap_or(Err(ExecutionError::Closed));

                    result?;
                }
                Step::WaitDrain(mut rx) => {
                    let _ = rx.wait_for(|done| *done).await;
                }
            }
        }
    }
}
