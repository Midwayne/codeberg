//! Backend abstraction trait implemented by both JSON and SQLite session stores.
use super::error::SessionError;
use super::types::{
    BackendKind, SaveOptions, SessionMeta, SessionPatch, SessionRecord, SessionSummary, UpsertInput,
};
use std::path::Path;

/// Storage backend abstraction implemented transparently by both JSON and SQLite stores.
pub trait SessionBackend: Send + Sync {
    fn kind(&self) -> BackendKind;
    fn dir(&self) -> &Path;
    fn revision(&self, id: &str) -> Result<Option<String>, SessionError>;
    fn load(&self, id: &str) -> Result<Option<SessionRecord>, SessionError>;
    fn page(
        &self,
        id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Option<SessionRecord>, SessionError>;
    fn meta(&self, id: &str) -> Result<Option<SessionMeta>, SessionError>;
    fn list(&self) -> Result<Vec<SessionSummary>, SessionError>;
    fn save(&self, record: &SessionRecord, options: &SaveOptions) -> Result<(), SessionError>;
    fn upsert(&self, input: &UpsertInput, now_ms: i64) -> Result<SessionRecord, SessionError>;
    fn patch(
        &self,
        id: &str,
        patch: &SessionPatch,
        now_ms: i64,
    ) -> Result<Option<SessionRecord>, SessionError>;
    fn set_message_pin(
        &self,
        id: &str,
        message_id: &str,
        pinned: bool,
    ) -> Result<Option<Vec<String>>, SessionError>;
    fn retitle(
        &self,
        id: &str,
        title: &str,
        run_id: &str,
        questions: &str,
    ) -> Result<Option<SessionRecord>, SessionError>;
    fn remove(&self, id: &str, expected_revision: Option<&str>) -> Result<(), SessionError>;
    fn remove_older(&self, id: &str, cutoff_ms: i64) -> Result<Option<u64>, SessionError>;
    fn has_saved_run(&self, meta: &SessionMeta) -> Result<bool, SessionError>;
    fn remember_saved_run(&self, meta: &SessionMeta) -> Result<(), SessionError>;
}
