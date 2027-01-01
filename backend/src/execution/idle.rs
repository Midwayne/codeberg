//! Shared supervisor state, detached startup task, and R4-4 idle worker reclamation.

use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::sleep;

use super::worker::WorkerProcess;
use super::{ExecutionConfig, ExecutionError};

pub(crate) type StartupResult = Result<Arc<WorkerProcess>, ExecutionError>;

pub(crate) enum WorkerState {
    Cold,
    Starting(watch::Receiver<Option<StartupResult>>),
    Running(Arc<WorkerProcess>),
    Draining(watch::Receiver<bool>),
    Closed,
}

pub(crate) struct SupervisorState {
    pub(crate) worker: WorkerState,
    pub(crate) active_turns: usize,
    pub(crate) last_activity: Instant,
    pub(crate) idle_epoch: u64,
    pub(crate) idle_task: Option<JoinHandle<()>>,
    pub(crate) crash_restarts: usize,
    pub(crate) reclaimed_count: u64,
}

pub(crate) struct SupervisorInner {
    pub(crate) config: ExecutionConfig,
    pub(crate) state: StdMutex<SupervisorState>,
}

pub(crate) fn spawn_startup(inner: Arc<SupervisorInner>, tx: watch::Sender<Option<StartupResult>>) {
    tokio::spawn(async move {
        let spawned = WorkerProcess::spawn(&inner.config).await;

        match spawned {
            Ok(worker) => {
                let closed = {
                    let mut state = inner.state.lock().expect("supervisor state lock");

                    if matches!(state.worker, WorkerState::Starting(_)) {
                        state.worker = WorkerState::Running(Arc::clone(&worker));
                        state.last_activity = Instant::now();
                        maybe_schedule_idle(&inner, &mut state);
                        false
                    } else {
                        true
                    }
                };

                if closed {
                    let _ = worker
                        .graceful_shutdown(inner.config.shutdown_timeout)
                        .await;
                    let _ = tx.send(Some(Err(ExecutionError::Closed)));
                } else {
                    let _ = tx.send(Some(Ok(worker)));
                }
            }
            Err(error) => {
                {
                    let mut state = inner.state.lock().expect("supervisor state lock");

                    if matches!(state.worker, WorkerState::Starting(_)) {
                        state.worker = WorkerState::Cold;
                        state.crash_restarts += 1;
                    }
                }

                let _ = tx.send(Some(Err(error)));
            }
        }
    });
}

pub(crate) fn release_turn_slot(inner: &Arc<SupervisorInner>) {
    let mut state = inner.state.lock().expect("supervisor state lock");
    state.active_turns = state.active_turns.saturating_sub(1);
    state.last_activity = Instant::now();

    maybe_schedule_idle(inner, &mut state);
}

pub(crate) fn maybe_schedule_idle(inner: &Arc<SupervisorInner>, state: &mut SupervisorState) {
    if state.active_turns > 0
        || inner.config.idle_timeout.is_zero()
        || !matches!(state.worker, WorkerState::Running(_))
    {
        return;
    }

    state.idle_epoch += 1;
    let epoch = state.idle_epoch;

    if let Some(task) = state.idle_task.take() {
        task.abort();
    }

    state.idle_task = Some(spawn_idle_reaper(Arc::clone(inner), epoch));
}

fn spawn_idle_reaper(inner: Arc<SupervisorInner>, expected_epoch: u64) -> JoinHandle<()> {
    tokio::spawn(async move {
        sleep(inner.config.idle_timeout).await;

        let transition = {
            let mut state = inner.state.lock().expect("supervisor state lock");

            if state.active_turns > 0
                || state.idle_epoch != expected_epoch
                || state.last_activity.elapsed() < inner.config.idle_timeout
            {
                return;
            }

            let (tx, rx) = watch::channel(false);
            match std::mem::replace(&mut state.worker, WorkerState::Draining(rx)) {
                WorkerState::Running(worker) => {
                    state.idle_task = None;
                    Some((worker, tx))
                }
                other => {
                    state.worker = other;
                    None
                }
            }
        };

        let Some((worker, tx)) = transition else {
            return;
        };

        let _ = worker
            .graceful_shutdown(inner.config.shutdown_timeout)
            .await;

        {
            let mut state = inner.state.lock().expect("supervisor state lock");

            if matches!(state.worker, WorkerState::Draining(_)) {
                state.worker = WorkerState::Cold;
            }

            state.reclaimed_count += 1;
        }

        let _ = tx.send(true);
    })
}
