//! Types, limits, and errors for the per-chat working list.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum entries kept in one chat's working list (retired ones included).
pub const MAX_WORKLIST_ENTRIES: usize = 500;

/// Maximum text length of a single working-list entry, in characters.
pub const MAX_ENTRY_CHARS: usize = 2_000;

/// Maximum entries recorded by one `worklist_add` call.
pub const MAX_ADD_ITEMS: usize = 20;

/// Errors returned by working-list validation, querying, or storage.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorklistError {
    #[error("{0}")]
    Validation(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Conflict(String),

    #[error("{0}")]
    Storage(String),
}

impl WorklistError {
    /// Stable error code surfaced to callers and tools.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "worklist_invalid_input",
            Self::NotFound(_) => "worklist_entry_not_found",
            Self::Conflict(_) => "worklist_entry_conflict",
            Self::Storage(_) => "worklist_storage_error",
        }
    }
}

/// Retirement metadata for an entry marked wrong or obsolete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetiredInfo {
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
}

/// One working-list entry matching `agent/src/core/worklist/types.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorklistEntry {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredInfo>,
}

/// Persisted working-list JSON envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorklistData {
    pub version: u32,
    pub next: u64,
    pub entries: Vec<WorklistEntry>,
}

impl Default for WorklistData {
    fn default() -> Self {
        empty_worklist()
    }
}

/// Create an empty version-1 working list.
pub fn empty_worklist() -> WorklistData {
    WorklistData {
        version: 1,
        next: 1,
        entries: Vec::new(),
    }
}

/// One new item passed to `worklist_add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewEntry {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

/// Duplicate match returned when an active entry already carries the exact text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateEntry {
    pub text: String,
    pub id: String,
}

/// Outcome of `add_entries`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddResult {
    pub added: Vec<WorklistEntry>,
    pub duplicates: Vec<DuplicateEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_added: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Input to `worklist_retire`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireInput {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<String>,
}

/// Outcome of `retire_entry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireResult {
    pub retired: WorklistEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<WorklistEntry>,
}

/// Input to `worklist_read`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_retired: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

/// Outcome of `query_worklist`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadResult {
    pub entries: Vec<WorklistEntry>,
    pub matched: usize,
    pub active: usize,
    pub retired: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}
