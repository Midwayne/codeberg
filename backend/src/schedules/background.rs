//! Durable per-chat background job lifecycle, restart recovery, and live cancellation (R3-2d).

use super::background_io::{read_job, scan_jobs, write_job};
use super::{
    now_unix_ms, BackgroundJob, BackgroundJobStatus, BackgroundJobSummary, ScheduleError,
    ScheduleStatus,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::Mutex;

pub const JOBS_DIR: &str = ".jobs";
pub const BACKGROUND_INTERRUPTED_ERROR: &str =
    "Codeberg stopped. This tool outcome is uncertain; it will not be called again automatically.";

type CancelHook = Arc<dyn Fn() + Send + Sync>;

/// Computes Node's deterministic 32-hex background job ID: `sha256("{chat}:{run}:{call}")[..32]`.
pub fn background_job_id(chat_id: &str, source_run_id: &str, call_id: &str) -> String {
    let input = format!("{chat_id}:{source_run_id}:{call_id}");
    let digest = Sha256::digest(input.as_bytes());
    let hex = format!("{digest:x}");

    hex[..32].to_owned()
}

/// Maps a durable background job status onto the public `/api/schedules` status vocabulary.
pub fn background_public_status(status: BackgroundJobStatus) -> ScheduleStatus {
    match status {
        BackgroundJobStatus::Running | BackgroundJobStatus::Cancelling => ScheduleStatus::Running,
        BackgroundJobStatus::Completed => ScheduleStatus::Completed,
        BackgroundJobStatus::Failed | BackgroundJobStatus::Interrupted => ScheduleStatus::Failed,
        BackgroundJobStatus::Cancelled => ScheduleStatus::Cancelled,
    }
}

/// Serialized durable store and restart-recovery owner for `<sessions_dir>/.jobs`.
#[derive(Clone)]
pub struct BackgroundStore {
    sessions_dir: PathBuf,
    serial_lock: Arc<Mutex<()>>,
    initialized: Arc<AtomicBool>,
    active_hooks: Arc<StdMutex<HashMap<String, (String, CancelHook)>>>,
    active_ops: Arc<AtomicUsize>,
}

impl BackgroundStore {
    pub fn new(sessions_dir: impl Into<PathBuf>) -> Self {
        Self {
            sessions_dir: sessions_dir.into(),
            serial_lock: Arc::new(Mutex::new(())),
            initialized: Arc::new(AtomicBool::new(false)),
            active_hooks: Arc::new(StdMutex::new(HashMap::new())),
            active_ops: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn sessions_dir(&self) -> &Path {
        &self.sessions_dir
    }

    pub fn busy(&self) -> bool {
        let active_jobs = self.active_hooks.lock().is_ok_and(|map| !map.is_empty());

        active_jobs || self.active_ops.load(Ordering::Acquire) > 0
    }

    pub fn has_active(&self, chat_id: &str) -> bool {
        self.active_hooks
            .lock()
            .is_ok_and(|map| map.values().any(|(chat, _)| chat == chat_id))
    }

    /// Registers a live in-process cancellation hook for an active background execution.
    pub fn register_active(&self, chat_id: &str, id: &str, cancel_hook: CancelHook) {
        if let Ok(mut map) = self.active_hooks.lock() {
            map.insert(id.to_owned(), (chat_id.to_owned(), cancel_hook));
        }
    }

    pub fn unregister_active(&self, id: &str) {
        if let Ok(mut map) = self.active_hooks.lock() {
            map.remove(id);
        }
    }

    /// Runs one-time startup recovery on the first call, settling orphaned unfinished jobs.
    pub async fn initialize(&self, now_ms: i64) -> Result<(), ScheduleError> {
        if self.initialized.load(Ordering::Acquire) {
            return Ok(());
        }

        let _guard = self.enter_serial().await;
        if self.initialized.load(Ordering::Acquire) {
            return Ok(());
        }

        self.recover_unlocked(now_ms)?;
        self.initialized.store(true, Ordering::Release);

        Ok(())
    }

    /// Recovers all unfinished (`running` / `cancelling`) records as `interrupted` without
    /// rewriting already-terminal records. Safe to call repeatedly across restarts.
    pub async fn recover(&self, now_ms: i64) -> Result<Vec<BackgroundJobSummary>, ScheduleError> {
        let _guard = self.enter_serial().await;
        let recovered = self.recover_unlocked(now_ms)?;
        self.initialized.store(true, Ordering::Release);

        Ok(recovered)
    }

    pub async fn get(&self, chat_id: &str, id: &str) -> Result<BackgroundJob, ScheduleError> {
        self.initialize(now_unix_ms()).await?;

        self.read(chat_id, id)?
            .ok_or_else(|| ScheduleError::NotFound("Background job not found in this chat.".into()))
    }

    pub async fn get_optional(
        &self,
        chat_id: &str,
        id: &str,
    ) -> Result<Option<BackgroundJob>, ScheduleError> {
        self.initialize(now_unix_ms()).await?;

        self.read(chat_id, id)
    }

    pub async fn list(&self, chat_id: &str) -> Result<Vec<BackgroundJobSummary>, ScheduleError> {
        self.initialize(now_unix_ms()).await?;

        let jobs = scan_jobs(&self.sessions_dir, Some(chat_id))?;

        Ok(jobs.into_iter().map(|job| job.summary()).collect())
    }

    pub async fn list_all(&self) -> Result<Vec<BackgroundJobSummary>, ScheduleError> {
        self.initialize(now_unix_ms()).await?;

        let jobs = scan_jobs(&self.sessions_dir, None)?;

        Ok(jobs.into_iter().map(|job| job.summary()).collect())
    }

    /// Forwards cancellation to a live active job; terminal jobs are returned untouched.
    pub async fn cancel(&self, chat_id: &str, id: &str) -> Result<BackgroundJob, ScheduleError> {
        self.initialize(now_unix_ms()).await?;

        let _guard = self.enter_serial().await;
        let mut job = self.read(chat_id, id)?.ok_or_else(|| {
            ScheduleError::NotFound("Background job not found in this chat.".into())
        })?;

        if !job.status.is_unfinished() {
            return Ok(job);
        }

        let hook = self.active_hooks.lock().ok().and_then(|map| {
            map.get(id)
                .filter(|(chat, _)| chat == chat_id)
                .map(|(_, hook)| Arc::clone(hook))
        });

        let Some(cancel_hook) = hook else {
            return Ok(job);
        };

        cancel_hook();
        job.status = BackgroundJobStatus::Cancelling;
        self.write(&job)?;

        Ok(job)
    }

    pub fn read(&self, chat_id: &str, id: &str) -> Result<Option<BackgroundJob>, ScheduleError> {
        read_job(&self.sessions_dir, chat_id, id)
    }

    pub fn write(&self, job: &BackgroundJob) -> Result<(), ScheduleError> {
        write_job(&self.sessions_dir, job)
    }

    fn recover_unlocked(&self, now_ms: i64) -> Result<Vec<BackgroundJobSummary>, ScheduleError> {
        let mut recovered = Vec::new();

        for mut job in scan_jobs(&self.sessions_dir, None)? {
            if !job.status.is_unfinished() {
                continue;
            }

            job.status = BackgroundJobStatus::Interrupted;
            job.error = Some(BACKGROUND_INTERRUPTED_ERROR.to_owned());
            job.finished_at = Some(now_ms);
            write_job(&self.sessions_dir, &job)?;

            recovered.push(job.summary());
        }

        Ok(recovered)
    }

    async fn enter_serial(&self) -> SerialGuard<'_> {
        self.active_ops.fetch_add(1, Ordering::AcqRel);
        let counter = CounterGuard(&self.active_ops);
        let lock = self.serial_lock.lock().await;

        SerialGuard {
            _lock: lock,
            _counter: counter,
        }
    }
}

struct CounterGuard<'a>(&'a AtomicUsize);

impl Drop for CounterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct SerialGuard<'a> {
    _lock: tokio::sync::MutexGuard<'a, ()>,
    _counter: CounterGuard<'a>,
}
