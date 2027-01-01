//! Serialized in-memory or atomic file-backed working-list storage.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

use super::types::{empty_worklist, WorklistData, WorklistError};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Validate a session ID so worklist paths can never escape `.worklists/`.
pub fn is_valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

enum Backend {
    Memory(WorklistData),
    File(PathBuf),
}

/// Async mutex-serialized working list supporting both memory and atomic JSON persistence.
pub struct WorklistStore {
    backend: Mutex<Backend>,
}

impl WorklistStore {
    /// Create an isolated in-memory working list (used for ephemeral terminal runs).
    pub fn in_memory() -> Self {
        Self {
            backend: Mutex::new(Backend::Memory(empty_worklist())),
        }
    }

    /// Open a file-backed working list at `<sessions_dir>/.worklists/<session_id>.json`.
    pub fn for_session(
        sessions_dir: impl AsRef<Path>,
        session_id: &str,
    ) -> Result<Self, WorklistError> {
        if !is_valid_session_id(session_id) {
            return Err(WorklistError::Validation(
                "This chat has no valid id for a working list.".to_owned(),
            ));
        }

        let path = sessions_dir
            .as_ref()
            .join(".worklists")
            .join(format!("{session_id}.json"));

        Ok(Self {
            backend: Mutex::new(Backend::File(path)),
        })
    }

    /// Read the current working list snapshot.
    pub async fn read(&self) -> Result<WorklistData, WorklistError> {
        let guard = self.backend.lock().await;

        load_locked(&guard).await
    }

    /// Atomically apply `mutate` under the store lock and persist any changes.
    pub async fn update<T, F>(&self, mutate: F) -> Result<T, WorklistError>
    where
        F: FnOnce(&mut WorklistData) -> Result<T, WorklistError>,
    {
        let mut guard = self.backend.lock().await;
        let mut data = load_locked(&guard).await?;
        let output = mutate(&mut data)?;

        save_locked(&mut guard, &data).await?;

        Ok(output)
    }
}

async fn load_locked(backend: &Backend) -> Result<WorklistData, WorklistError> {
    match backend {
        Backend::Memory(data) => Ok(data.clone()),
        Backend::File(path) => match tokio::fs::read_to_string(path).await {
            Ok(raw) => parse_worklist(&raw),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(empty_worklist()),
            Err(err) => Err(WorklistError::Storage(format!(
                "Cannot read the working list: {err}"
            ))),
        },
    }
}

async fn save_locked(backend: &mut Backend, data: &WorklistData) -> Result<(), WorklistError> {
    match backend {
        Backend::Memory(slot) => {
            *slot = data.clone();
            Ok(())
        }
        Backend::File(path) => write_atomic(path, data).await,
    }
}

fn parse_worklist(raw: &str) -> Result<WorklistData, WorklistError> {
    let data: WorklistData = serde_json::from_str(raw).map_err(|_| {
        WorklistError::Storage("Cannot read the working list: invalid JSON.".to_owned())
    })?;

    if data.version != 1 {
        return Err(WorklistError::Storage(
            "Cannot read the working list: unknown format.".to_owned(),
        ));
    }

    Ok(data)
}

async fn write_atomic(path: &Path, data: &WorklistData) -> Result<(), WorklistError> {
    let parent = path
        .parent()
        .ok_or_else(|| WorklistError::Storage("Invalid working-list path.".to_owned()))?;

    tokio::fs::create_dir_all(parent).await.map_err(|err| {
        WorklistError::Storage(format!("Cannot create working-list directory: {err}"))
    })?;

    let json = serde_json::to_string(data)
        .map_err(|err| WorklistError::Storage(format!("Cannot serialize working list: {err}")))?;

    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.{}.{seq}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("worklist"),
        std::process::id(),
    );
    let tmp_path = parent.join(tmp_name);

    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|err| WorklistError::Storage(format!("Cannot write working list: {err}")))?;
    file.write_all(json.as_bytes())
        .await
        .map_err(|err| WorklistError::Storage(format!("Cannot write working list: {err}")))?;
    file.flush()
        .await
        .map_err(|err| WorklistError::Storage(format!("Cannot flush working list: {err}")))?;

    tokio::fs::rename(&tmp_path, path)
        .await
        .map_err(|err| WorklistError::Storage(format!("Cannot commit working list: {err}")))?;

    Ok(())
}
