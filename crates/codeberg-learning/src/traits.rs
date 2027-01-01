//! Narrow interface decoupling Knowledge workflows from Learning HTTP/dataset runtimes.

use async_trait::async_trait;
use serde_json::Value;

use crate::error::LearningError;

/// Portable memory pack payload produced by Knowledge export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortablePack {
    pub content_type: &'static str,
    pub extension: &'static str,
    pub body: Vec<u8>,
}

/// Controller implemented by the Knowledge subsystem (`M6-a`) and optionally invoked by
/// Learning API orchestration (`M6-b`) while keeping the two domains strictly separated.
#[async_trait]
pub trait KnowledgeController: Send + Sync {
    /// Returns the latest codebase study status snapshot.
    async fn codebase_status(&self) -> Result<Value, LearningError>;

    /// Triggers an on-demand codebase study pass and returns the resulting status snapshot.
    async fn trigger_codebase_study(&self) -> Result<Value, LearningError>;

    /// Requests a dreaming consolidation run and returns the queued/created response payload.
    async fn request_dreaming(&self) -> Result<Value, LearningError>;

    /// Applies, undoes, or dismisses a dreaming report (`apply` | `undo` | `dismiss`).
    async fn decide_dreaming(&self, report_id: &str, action: &str) -> Result<Value, LearningError>;

    /// Returns portable memory pack readiness and pending backfill status.
    async fn portable_status(&self) -> Result<Value, LearningError>;

    /// Exports the portable memory pack in `markdown` or `json` format.
    async fn export_portable(&self, format: &str) -> Result<PortablePack, LearningError>;

    /// Cancels any active background codebase study (called on opt-out or shutdown).
    fn cancel_study(&self) {}
}
