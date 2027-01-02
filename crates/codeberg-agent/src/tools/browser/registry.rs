//! Internal session table and scoped teardown registry for Browser Use.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tempfile::{Builder, TempDir};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::config::BrowserConfig;
use super::error::BrowserError;
use super::process::BrowserWorker;
use super::sessions::BrowserSessionInfo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SessionOwner {
    pub(super) project_id: String,
    pub(super) chat_id: String,
}

pub(super) struct BrowserSession {
    pub(super) id: String,
    pub(super) owner: SessionOwner,
    pub(super) settings_path: Option<PathBuf>,
    pub(super) worker: BrowserWorker,
    pub(super) _tempdir: TempDir,
    pub(super) retained: AtomicBool,
}

pub(super) struct ActiveTask {
    pub(super) owner: SessionOwner,
    pub(super) settings_path: Option<PathBuf>,
    pub(super) cancel: CancellationToken,
}

pub(super) struct SessionRegistry {
    sessions: Mutex<HashMap<String, Arc<BrowserSession>>>,
    active: Mutex<HashMap<String, ActiveTask>>,
}

impl SessionRegistry {
    pub(super) fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
        }
    }

    pub(super) async fn register_task(
        &self,
        owner: &SessionOwner,
        settings_path: &Option<PathBuf>,
        cancel: &CancellationToken,
    ) -> String {
        let task_id = Uuid::new_v4().to_string();

        self.active.lock().await.insert(
            task_id.clone(),
            ActiveTask {
                owner: owner.clone(),
                settings_path: settings_path.clone(),
                cancel: cancel.clone(),
            },
        );

        task_id
    }

    pub(super) async fn unregister_task(&self, task_id: &str) {
        self.active.lock().await.remove(task_id);
    }

    pub(super) async fn create_session(
        &self,
        config: &BrowserConfig,
        owner: &SessionOwner,
        cancel: &CancellationToken,
    ) -> Result<Arc<BrowserSession>, BrowserError> {
        let tempdir = Builder::new()
            .prefix("codeberg-browser-")
            .tempdir()
            .map_err(|err| BrowserError::SpawnFailed(err.to_string()))?;

        if cancel.is_cancelled() {
            return Err(BrowserError::Cancelled);
        }

        let worker = BrowserWorker::spawn(config, tempdir.path())?;
        let id = Uuid::new_v4().to_string();
        let entry = Arc::new(BrowserSession {
            id: id.clone(),
            owner: owner.clone(),
            settings_path: config.settings_path.clone(),
            worker,
            _tempdir: tempdir,
            retained: AtomicBool::new(false),
        });

        self.sessions.lock().await.insert(id, Arc::clone(&entry));

        Ok(entry)
    }

    pub(super) async fn find_session(
        &self,
        project_id: &str,
        chat_id: &str,
        settings_path: &Option<PathBuf>,
        session_id: &str,
    ) -> Result<Arc<BrowserSession>, BrowserError> {
        let sessions = self.sessions.lock().await;
        let Some(entry) = sessions.get(session_id) else {
            return Err(BrowserError::SessionUnavailable);
        };

        if entry.owner.project_id != project_id
            || entry.owner.chat_id != chat_id
            || &entry.settings_path != settings_path
        {
            return Err(BrowserError::SessionUnavailable);
        }

        Ok(Arc::clone(entry))
    }

    pub(super) async fn list_sessions(
        &self,
        project_id: &str,
        chat_id: &str,
        settings_path: &Option<PathBuf>,
    ) -> Vec<BrowserSessionInfo> {
        let sessions = self.sessions.lock().await;
        let mut out: Vec<BrowserSessionInfo> = sessions
            .values()
            .filter(|entry| {
                entry.retained.load(Ordering::Acquire)
                    && entry.owner.project_id == project_id
                    && entry.owner.chat_id == chat_id
                    && &entry.settings_path == settings_path
            })
            .map(|entry| BrowserSessionInfo {
                session_id: entry.id.clone(),
                busy: entry.worker.is_busy(),
            })
            .collect();

        out.sort_by(|a, b| a.session_id.cmp(&b.session_id));

        out
    }

    pub(super) async fn dispose_session(&self, entry: &Arc<BrowserSession>) {
        self.sessions.lock().await.remove(&entry.id);
        entry.retained.store(false, Ordering::Release);
        entry.worker.close().await;
    }

    pub(super) async fn teardown_matching<F>(&self, predicate: F)
    where
        F: Fn(&SessionOwner, Option<&Path>) -> bool,
    {
        let tokens: Vec<CancellationToken> = self
            .active
            .lock()
            .await
            .values()
            .filter(|task| predicate(&task.owner, task.settings_path.as_deref()))
            .map(|task| task.cancel.clone())
            .collect();

        for token in tokens {
            token.cancel();
        }

        let doomed: Vec<Arc<BrowserSession>> = {
            let mut sessions = self.sessions.lock().await;
            let ids: Vec<String> = sessions
                .iter()
                .filter(|(_, entry)| predicate(&entry.owner, entry.settings_path.as_deref()))
                .map(|(id, _)| id.clone())
                .collect();

            ids.into_iter()
                .filter_map(|id| sessions.remove(&id))
                .collect()
        };

        for entry in doomed {
            entry.retained.store(false, Ordering::Release);
            entry.worker.close().await;
        }
    }
}
