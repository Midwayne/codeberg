//! Project-owned durable scheduler facade, CRUD mutations, timer loop, and graceful drain.

use super::{
    new_schedule, now_unix_ms, occurrence_request_id, reserve_schedule, scheduled_selection,
    BackgroundStore, ScheduleDispatcher, ScheduleError, ScheduleInput, ScheduleOwner,
    ScheduleStatus, ScheduleStore, ScheduledRun,
};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;

type DispatchGate = Arc<dyn Fn() -> bool + Send + Sync>;

/// Durable wake-up owner for one project, independent of open browser tabs.
pub struct ProjectScheduler {
    pub(super) store: ScheduleStore,
    pub(super) background: BackgroundStore,
    pub(super) dispatcher: Arc<dyn ScheduleDispatcher>,
    pub(super) can_dispatch: DispatchGate,
    pub(super) closed: Arc<AtomicBool>,
    pub(super) tick_in_flight: Arc<AtomicBool>,
    pub(super) tick_lock: Arc<Mutex<()>>,
    pub(super) unreadable: Arc<StdMutex<HashSet<String>>>,
    stop_notify: Arc<Notify>,
    timer_handle: Mutex<Option<JoinHandle<()>>>,
}

impl ProjectScheduler {
    pub fn new(sessions_dir: impl Into<PathBuf>, dispatcher: Arc<dyn ScheduleDispatcher>) -> Self {
        let dir = sessions_dir.into();

        Self {
            store: ScheduleStore::new(&dir),
            background: BackgroundStore::new(&dir),
            dispatcher,
            can_dispatch: Arc::new(|| true),
            closed: Arc::new(AtomicBool::new(false)),
            tick_in_flight: Arc::new(AtomicBool::new(false)),
            tick_lock: Arc::new(Mutex::new(())),
            unreadable: Arc::new(StdMutex::new(HashSet::new())),
            stop_notify: Arc::new(Notify::new()),
            timer_handle: Mutex::new(None),
        }
    }

    pub fn with_can_dispatch(mut self, gate: DispatchGate) -> Self {
        self.can_dispatch = gate;
        self
    }

    pub fn with_background(mut self, background: BackgroundStore) -> Self {
        self.background = background;
        self
    }

    pub fn store(&self) -> &ScheduleStore {
        &self.store
    }

    pub fn background(&self) -> &BackgroundStore {
        &self.background
    }

    pub fn busy(&self) -> bool {
        self.store.busy()
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Starts the periodic wake-up loop (no-op if already started or closed).
    pub async fn start(self: &Arc<Self>) {
        self.start_with_interval(Duration::from_secs(1)).await;
    }

    /// Starts the periodic wake-up loop with a custom interval (useful for tests).
    pub async fn start_with_interval(self: &Arc<Self>, period: Duration) {
        if self.is_closed() {
            return;
        }

        let mut slot = self.timer_handle.lock().await;
        if slot.is_some() || self.is_closed() {
            return;
        }

        let scheduler = Arc::clone(self);
        let stop = Arc::clone(&self.stop_notify);

        let handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            loop {
                tokio::select! {
                    biased;
                    () = stop.notified() => break,
                    _ = interval.tick() => {
                        if scheduler.is_closed() {
                            break;
                        }
                        let _ = scheduler.tick_now().await;
                    }
                }
            }
        });

        *slot = Some(handle);
    }

    /// Stops periodic ticks and drains any in-flight tick and serialized queue mutation.
    pub async fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.stop_notify.notify_waiters();

        let handle = { self.timer_handle.lock().await.take() };
        if let Some(task) = handle {
            let _ = task.await;
        }

        let _tick = self.tick_lock.lock().await;
        self.store.serial(async {}).await;
    }

    pub async fn create_now(
        &self,
        owner: ScheduleOwner,
        input: ScheduleInput,
    ) -> Result<ScheduledRun, ScheduleError> {
        self.create(owner, input, now_unix_ms()).await
    }

    pub async fn create(
        &self,
        owner: ScheduleOwner,
        input: ScheduleInput,
        now_ms: i64,
    ) -> Result<ScheduledRun, ScheduleError> {
        let mut job = new_schedule(&owner, &input, now_ms)?;

        self.store
            .serial(async move {
                if self.is_closed() {
                    return Err(ScheduleError::Stopping("The scheduler is stopping.".into()));
                }

                let mut jobs = reserve_schedule(self.store.read()?, &owner.chat_id)?;

                if let Some(ids) = job.background_job_ids.as_deref() {
                    for id in ids {
                        self.background.get(&owner.chat_id, id).await?;
                    }
                }

                if job.selection.is_none() {
                    let source = self
                        .dispatcher
                        .find_run(&owner.chat_id, Some(&owner.source_run_id))
                        .await?;
                    job.selection = scheduled_selection(source.and_then(|run| run.selection));
                }

                jobs.push(job.clone());
                self.store.write(&jobs)?;

                Ok(job)
            })
            .await
    }

    pub async fn list(&self, chat_id: &str) -> Result<Vec<ScheduledRun>, ScheduleError> {
        let chat_id = chat_id.to_owned();

        self.store
            .serial(async move {
                Ok(self
                    .store
                    .read()?
                    .into_iter()
                    .filter(|job| job.chat_id == chat_id)
                    .collect())
            })
            .await
    }

    pub async fn list_all(&self) -> Result<Vec<ScheduledRun>, ScheduleError> {
        self.store.serial(async { self.store.read() }).await
    }

    pub async fn cancel(&self, chat_id: &str, id: &str) -> Result<ScheduledRun, ScheduleError> {
        let chat_id = chat_id.to_owned();
        let id = id.to_owned();

        self.store
            .serial(async move {
                let mut jobs = self.store.read()?;
                let Some(job) = jobs
                    .iter_mut()
                    .find(|item| item.id == id && item.chat_id == chat_id)
                else {
                    return Err(ScheduleError::NotFound(
                        "Scheduled run not found in this chat.".into(),
                    ));
                };

                job.status = ScheduleStatus::Cancelled;
                let updated = job.clone();
                self.store.write(&jobs)?;

                Ok(updated)
            })
            .await
    }

    /// Cancels a schedule durably and aborts its currently running occurrence if still active.
    pub async fn cancel_and_abort(
        &self,
        chat_id: &str,
        id: &str,
    ) -> Result<(ScheduledRun, bool), ScheduleError> {
        let cancelled = self.cancel(chat_id, id).await?;
        let req_id = occurrence_request_id(&cancelled);
        let stopping = self.dispatcher.abort_request(chat_id, &req_id).await?;

        Ok((cancelled, stopping))
    }
}
