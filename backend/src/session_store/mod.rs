//! Rust session store facade owning per-project write serialization across JSON and SQLite.
mod backend;
mod blobs;
mod domain;
mod error;
mod fs_ops;
pub mod gate;
mod json_meta;
pub mod json_writer;
mod layout;
pub mod reconstruct;
mod reconstruct_approval;
mod reconstruct_stream;
mod reconstruct_tool_parts;
mod reconstruct_tools;
mod records;
mod sqlite_tx;
pub mod sqlite_writer;
mod store_ops;
mod title;
mod types;

pub use backend::SessionBackend;
pub use blobs::SPILL_CHARS;
pub use error::{is_valid_message_id, is_valid_session_id, normalize_session_title, SessionError};
pub use gate::{CleanupGuard, ResourceGuard, WriteGate, WriteGuard};
pub use json_writer::JsonSessionBackend;
pub use reconstruct::{
    fold_persistence_chunks, reconstruct_assistant_message, save_run_session, RunSnapshot,
    SaveRunOutcome,
};
pub use sqlite_writer::SqliteSessionBackend;
pub use types::{
    BackendKind, ModelSelection, SaveOptions, SessionMeta, SessionPatch, SessionRecord,
    SessionSummary, StoreMode, UpsertInput,
};

use domain::now_ms;
use layout::detect_store_kind;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex as AsyncMutex;

/// Per-project session store facade coordinating serialized writes across JSON or SQLite.
#[derive(Clone)]
pub struct SessionStore {
    backend: Arc<dyn SessionBackend>,
    serialize: Arc<AsyncMutex<()>>,
}

impl fmt::Debug for SessionStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionStore")
            .field("dir", &self.backend.dir())
            .field("kind", &self.backend.kind())
            .finish()
    }
}

impl SessionStore {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, SessionError> {
        Self::open_with_mode(dir, StoreMode::Auto)
    }

    pub fn open_json(dir: impl AsRef<Path>) -> Result<Self, SessionError> {
        Self::open_with_mode(dir, StoreMode::Json)
    }

    pub fn open_sqlite(dir: impl AsRef<Path>) -> Result<Self, SessionError> {
        Self::open_with_mode(dir, StoreMode::Sqlite)
    }

    pub fn open_with_mode(dir: impl AsRef<Path>, mode: StoreMode) -> Result<Self, SessionError> {
        let path: PathBuf = dir.as_ref().to_path_buf();
        let kind = detect_store_kind(&path, mode)?;

        let backend: Arc<dyn SessionBackend> = match kind {
            BackendKind::Json => Arc::new(JsonSessionBackend::open(path)?),
            BackendKind::Sqlite => Arc::new(SqliteSessionBackend::open(path)?),
        };

        Ok(Self::from_backend(backend))
    }

    pub fn from_backend(backend: Arc<dyn SessionBackend>) -> Self {
        Self {
            backend,
            serialize: Arc::new(AsyncMutex::new(())),
        }
    }

    pub fn dir(&self) -> &Path {
        self.backend.dir()
    }

    pub fn kind(&self) -> BackendKind {
        self.backend.kind()
    }

    pub async fn revision(&self, id: &str) -> Result<Option<String>, SessionError> {
        let id = id.to_owned();
        self.run_blocking(move |backend| backend.revision(&id))
            .await
    }

    pub async fn load(&self, id: &str) -> Result<Option<SessionRecord>, SessionError> {
        let id = id.to_owned();
        self.run_blocking(move |backend| backend.load(&id)).await
    }

    pub async fn page(
        &self,
        id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Option<SessionRecord>, SessionError> {
        let id = id.to_owned();
        self.run_blocking(move |backend| backend.page(&id, offset, limit))
            .await
    }

    pub async fn meta(&self, id: &str) -> Result<Option<SessionMeta>, SessionError> {
        let id = id.to_owned();
        self.run_blocking(move |backend| backend.meta(&id)).await
    }

    pub async fn list(&self) -> Result<Vec<SessionSummary>, SessionError> {
        self.run_blocking(|backend| backend.list()).await
    }

    pub async fn save(&self, record: &SessionRecord) -> Result<(), SessionError> {
        self.save_with_options(record, SaveOptions::default()).await
    }

    pub async fn save_with_options(
        &self,
        record: &SessionRecord,
        options: SaveOptions,
    ) -> Result<(), SessionError> {
        let record = record.clone();
        self.run_serialized(move |backend| backend.save(&record, &options))
            .await
    }

    pub async fn upsert(&self, input: UpsertInput) -> Result<SessionRecord, SessionError> {
        self.run_serialized(move |backend| backend.upsert(&input, now_ms()))
            .await
    }

    pub async fn patch(
        &self,
        id: &str,
        patch: SessionPatch,
    ) -> Result<Option<SessionRecord>, SessionError> {
        let id = id.to_owned();
        self.run_serialized(move |backend| backend.patch(&id, &patch, now_ms()))
            .await
    }

    pub(crate) async fn run_serialized<T, F>(&self, op: F) -> Result<T, SessionError>
    where
        T: Send + 'static,
        F: FnOnce(&dyn SessionBackend) -> Result<T, SessionError> + Send + 'static,
    {
        let _guard = self.serialize.lock().await;
        self.run_blocking(op).await
    }

    pub(crate) async fn run_blocking<T, F>(&self, op: F) -> Result<T, SessionError>
    where
        T: Send + 'static,
        F: FnOnce(&dyn SessionBackend) -> Result<T, SessionError> + Send + 'static,
    {
        let backend = Arc::clone(&self.backend);
        tokio::task::spawn_blocking(move || op(backend.as_ref()))
            .await
            .map_err(|err| SessionError::Io(std::io::Error::other(err)))?
    }
}
