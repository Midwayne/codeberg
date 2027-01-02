//! Durable learning job queue types and bucket summary counts.

use serde::{Deserialize, Serialize};

pub use super::queue_policy::{
    classify_failure, is_outage, is_transient_failure, learning_enabled_from_env, BACKOFF_MS,
    DEFAULT_LEASE_MS, MAX_ATTEMPTS, MAX_RETRY_CYCLES, OUTAGE_COOLDOWN_MS,
};

/// Background job kinds sharing `<learning_root>/jobs/<status>/<job_id>.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    ExtractKnowledge,
    ExtractDataset,
    ConsolidateKnowledge,
    EvaluateOutput,
    ExtractProfile,
    SyncPortable,
    RewritePortable,
}

impl JobKind {
    /// Returns the persisted snake_case job kind identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExtractKnowledge => "extract_knowledge",
            Self::ExtractDataset => "extract_dataset",
            Self::ConsolidateKnowledge => "consolidate_knowledge",
            Self::EvaluateOutput => "evaluate_output",
            Self::ExtractProfile => "extract_profile",
            Self::SyncPortable => "sync_portable",
            Self::RewritePortable => "rewrite_portable",
        }
    }
}

/// Queue bucket names matching `local_views::learning::status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Processing,
    Completed,
    Failed,
}

impl JobStatus {
    pub const ALL: [Self; 4] = [
        Self::Pending,
        Self::Processing,
        Self::Completed,
        Self::Failed,
    ];

    /// Returns the directory name under `<learning_root>/jobs/`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Processing => "processing",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// Failure category governing retry backoff and outage recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FailureCategory {
    NetworkError,
    ModelError,
    RateLimited,
    ProviderUnavailable,
    RepositoryUnavailable,
    InvalidResponse,
    ProcessCrash,
    PermanentError,
}

/// Persisted job record stored at `<learning_root>/jobs/<status>/<job_id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearningJob {
    pub job_id: String,

    #[serde(rename = "type")]
    pub kind: JobKind,

    pub interaction_id: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_version: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_code_revision: Option<String>,

    #[serde(default)]
    pub source_refresh: bool,

    pub created_at: String,
    pub updated_at: String,

    #[serde(default)]
    pub attempt_count: u32,

    pub status: JobStatus,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error_category: Option<FailureCategory>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_attempt_at: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_attempt_at: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_expires_at: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rerun_requested: Option<bool>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_cycles: Option<u32>,
}

/// Summary counts for all four durable queue buckets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueCounts {
    pub pending: usize,
    pub processing: usize,
    pub completed: usize,
    pub failed: usize,
}
