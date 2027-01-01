//! Core Learning event, feedback, and identifier types matching `local_views::learning`.

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use super::attempt_types::{
    AttemptRecord, AttemptTokenUsage, RepositoryVersion, RetrievedResult, ToolInvocation,
    TrajectoryStep,
};

/// Authoritative feedback label mapping indexed by integer rating (`0..=3`).
pub const FEEDBACK_LABELS: [&str; 4] =
    ["not_useful", "partially_useful", "mostly_correct", "solved"];

const MAX_SESSION_ID_LEN: usize = 64;

/// Persisted `feedback_recorded` payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackRecord {
    pub feedback_id: String,
    pub attempt_id: String,
    pub timestamp: String,
    pub rating: u8,
    pub label: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes_feedback_id: Option<String>,
}

/// Append-only event stored in `<learning_root>/events/<YYYY-MM-DD>.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum LearningEvent {
    #[serde(rename = "attempt_recorded")]
    AttemptRecorded {
        event_id: String,
        timestamp: String,
        attempt: Box<AttemptRecord>,
    },

    #[serde(rename = "feedback_recorded")]
    FeedbackRecorded {
        event_id: String,
        timestamp: String,
        feedback: FeedbackRecord,
    },
}

impl LearningEvent {
    /// Returns the ISO-8601 UTC event timestamp.
    pub fn timestamp(&self) -> &str {
        match self {
            Self::AttemptRecorded { timestamp, .. } | Self::FeedbackRecorded { timestamp, .. } => {
                timestamp
            }
        }
    }
}

/// Computes `<prefix>-<24 lowercase hex>` matching `agent/src/core/learning/store/identity.ts`.
pub fn stable_id(prefix: &str, parts: &[&str]) -> String {
    let joined = parts.join("\0");
    let digest = Sha256::digest(joined.as_bytes());
    let hex_str = hex::encode(digest);

    format!("{prefix}-{}", &hex_str[..24])
}

/// Checks `<prefix><24 lowercase hex>` matching `local_views::learning::events::is_valid_hex_id`.
pub fn is_valid_hex_id(id: &str, prefix: &str) -> bool {
    let Some(rest) = id.strip_prefix(prefix) else {
        return false;
    };

    rest.len() == 24
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

/// Checks session ID safety matching `session_store::is_valid_session_id`.
pub fn is_valid_session_id(id: &str) -> bool {
    (1..=MAX_SESSION_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Formats the current UTC instant with millisecond precision matching JavaScript `toISOString()`.
pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
