//! Serialized atomic schedule store (`<sessions_dir>/.schedules/queue.json`) and startup discovery.

use super::fs_ops::{ensure_nested_dir, open_dir_nofollow, with_project_lock, write_json_atomic};
use super::{is_valid_id, ScheduleError, ScheduledRun};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

#[cfg(not(unix))]
use super::fs_ops::read_regular_path;
#[cfg(unix)]
use super::fs_ops::{open_subdir_nofollow, read_regular_nofollow};
#[cfg(unix)]
use crate::projects::{discover_queues, QueueDiscovery};
#[cfg(unix)]
use std::io;

pub const SCHEDULES_DIR: &str = ".schedules";
pub const QUEUE_FILE: &str = "queue.json";

/// Resolves `<home>/projects/<project_id>/web-sessions` after validating `project_id`.
pub fn project_sessions_dir(home: &Path, project_id: &str) -> Result<PathBuf, ScheduleError> {
    if !is_valid_id(project_id) {
        return Err(ScheduleError::InvalidInput("Invalid project ID.".into()));
    }

    Ok(home.join("projects").join(project_id).join("web-sessions"))
}

/// Bounded startup discovery delegating to `crate::projects::discover_queues` so idle
/// projects stay uninitialized and unreadable/linked projects do not strand later ones.
#[cfg(unix)]
pub fn discover_pending_queues(home: &Path) -> io::Result<QueueDiscovery> {
    discover_queues(home)
}

/// Single-project owner serializing schedule queue mutations and flushing each transition.
#[derive(Clone)]
pub struct ScheduleStore {
    sessions_dir: PathBuf,
    serial_lock: Arc<Mutex<()>>,
    active_ops: Arc<AtomicUsize>,
}

impl ScheduleStore {
    pub fn new(sessions_dir: impl Into<PathBuf>) -> Self {
        Self {
            sessions_dir: sessions_dir.into(),
            serial_lock: Arc::new(Mutex::new(())),
            active_ops: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn sessions_dir(&self) -> &Path {
        &self.sessions_dir
    }

    pub fn queue_path(&self) -> PathBuf {
        self.sessions_dir.join(SCHEDULES_DIR).join(QUEUE_FILE)
    }

    pub fn busy(&self) -> bool {
        self.active_ops.load(Ordering::Acquire) > 0
    }

    /// Runs `action` exclusively under this store's per-project async serialization gate.
    pub async fn serial<T, F>(&self, action: F) -> T
    where
        F: Future<Output = T>,
    {
        self.active_ops.fetch_add(1, Ordering::AcqRel);
        let _guard = ActiveOpGuard(&self.active_ops);
        let _lock = self.serial_lock.lock().await;

        action.await
    }

    /// Reads the durable queue from `<sessions_dir>/.schedules/queue.json`.
    pub fn read(&self) -> Result<Vec<ScheduledRun>, ScheduleError> {
        with_project_lock(&self.sessions_dir, false, || self.read_unlocked())
    }

    /// Atomically persists the queue to `<sessions_dir>/.schedules/queue.json`.
    pub fn write(&self, jobs: &[ScheduledRun]) -> Result<(), ScheduleError> {
        with_project_lock(&self.sessions_dir, true, || {
            let dir_handle = ensure_nested_dir(&self.sessions_dir, &[SCHEDULES_DIR])?;
            let dir_path = self.sessions_dir.join(SCHEDULES_DIR);

            write_json_atomic(&dir_handle, &dir_path, QUEUE_FILE, jobs)
        })
    }

    #[cfg(unix)]
    fn read_unlocked(&self) -> Result<Vec<ScheduledRun>, ScheduleError> {
        let Some(sessions) = open_dir_nofollow(&self.sessions_dir)? else {
            return Ok(Vec::new());
        };

        let Some(schedules_dir) = open_subdir_nofollow(&sessions, SCHEDULES_DIR)? else {
            return Ok(Vec::new());
        };

        let Some(bytes) = read_regular_nofollow(&schedules_dir, QUEUE_FILE)? else {
            return Ok(Vec::new());
        };

        parse_queue(&bytes)
    }

    #[cfg(not(unix))]
    fn read_unlocked(&self) -> Result<Vec<ScheduledRun>, ScheduleError> {
        let Some(bytes) = read_regular_path(&self.queue_path())? else {
            return Ok(Vec::new());
        };

        parse_queue(&bytes)
    }
}

fn parse_queue(bytes: &[u8]) -> Result<Vec<ScheduledRun>, ScheduleError> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;

    if !value.is_array() {
        return Err(ScheduleError::InvalidData(
            "Invalid scheduled run storage.".into(),
        ));
    }

    Ok(serde_json::from_value(value)?)
}

struct ActiveOpGuard<'a>(&'a AtomicUsize);

impl Drop for ActiveOpGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
