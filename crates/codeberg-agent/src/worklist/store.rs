//! Serialized in-memory or atomic file-backed working-list storage.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Weak};

use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

use super::types::{empty_worklist, WorklistData, WorklistError};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

static FILE_LOCKS: LazyLock<std::sync::Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> =
    LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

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
    Memory(Mutex<WorklistData>),
    File { path: PathBuf, lock: Arc<Mutex<()>> },
}

/// Async mutex-serialized working list supporting both memory and atomic JSON persistence.
pub struct WorklistStore {
    backend: Backend,
}

impl WorklistStore {
    /// Create an isolated in-memory working list (used for ephemeral terminal runs).
    pub fn in_memory() -> Self {
        Self {
            backend: Backend::Memory(Mutex::new(empty_worklist())),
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

        let base = canonical_lock_key(sessions_dir.as_ref());
        let path = base.join(".worklists").join(format!("{session_id}.json"));
        let lock = shared_file_lock(&path);

        Ok(Self {
            backend: Backend::File { path, lock },
        })
    }

    /// Read the current working list snapshot.
    pub async fn read(&self) -> Result<WorklistData, WorklistError> {
        match &self.backend {
            Backend::Memory(slot) => Ok(slot.lock().await.clone()),
            Backend::File { path, lock } => {
                let _guard = lock.lock().await;
                read_file_worklist(path).await
            }
        }
    }

    /// Atomically apply `mutate` under the store lock and persist any changes.
    pub async fn update<T, F>(&self, mutate: F) -> Result<T, WorklistError>
    where
        F: FnOnce(&mut WorklistData) -> Result<T, WorklistError>,
    {
        match &self.backend {
            Backend::Memory(slot) => {
                let mut guard = slot.lock().await;
                let mut next = guard.clone();
                let output = mutate(&mut next)?;
                *guard = next;
                Ok(output)
            }
            Backend::File { path, lock } => {
                let _guard = lock.lock().await;
                let mut data = read_file_worklist(path).await?;
                let output = mutate(&mut data)?;
                write_atomic(path, &data).await?;
                Ok(output)
            }
        }
    }
}

fn shared_file_lock(path: &Path) -> Arc<Mutex<()>> {
    let key = canonical_lock_key(path);
    let mut map = FILE_LOCKS
        .lock()
        .expect("worklist file-lock registry poisoned");

    map.retain(|_, weak| weak.strong_count() > 0);

    if let Some(existing) = map.get(&key).and_then(Weak::upgrade) {
        return existing;
    }

    let lock = Arc::new(Mutex::new(()));
    map.insert(key, Arc::downgrade(&lock));

    lock
}

fn canonical_lock_key(path: &Path) -> PathBuf {
    let mut cur = path;
    let mut tail = Vec::new();

    loop {
        if let Ok(real) = std::fs::canonicalize(cur) {
            return tail
                .into_iter()
                .rev()
                .fold(real, |acc, part| acc.join(part));
        }

        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_os_string());
                cur = parent;
            }
            _ => {
                if cur.as_os_str().is_empty() {
                    if let Ok(real) = std::fs::canonicalize(".") {
                        return tail
                            .into_iter()
                            .rev()
                            .fold(real, |acc, part| acc.join(part));
                    }
                }

                return path.to_path_buf();
            }
        }
    }
}

async fn read_file_worklist(path: &Path) -> Result<WorklistData, WorklistError> {
    match tokio::fs::read_to_string(path).await {
        Ok(raw) => parse_worklist(&raw),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(empty_worklist()),
        Err(err) => Err(WorklistError::Storage(format!(
            "Cannot read the working list: {err}"
        ))),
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

    let write_result: Result<(), WorklistError> = async {
        let mut file = tokio::fs::File::create(&tmp_path)
            .await
            .map_err(|err| WorklistError::Storage(format!("Cannot write working list: {err}")))?;
        file.write_all(json.as_bytes())
            .await
            .map_err(|err| WorklistError::Storage(format!("Cannot write working list: {err}")))?;
        file.flush()
            .await
            .map_err(|err| WorklistError::Storage(format!("Cannot flush working list: {err}")))?;
        drop(file);

        tokio::fs::rename(&tmp_path, path)
            .await
            .map_err(|err| WorklistError::Storage(format!("Cannot commit working list: {err}")))?;

        Ok(())
    }
    .await;

    if let Err(err) = write_result {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err);
    }

    Ok(())
}
