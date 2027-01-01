//! Core data types, error codes, and session persistence hooks for active runs.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::fmt;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

pub use super::entry::JournalEntry;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Running,
    Completed,
    Stopped,
    Failed,
    Interrupted,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl RunError {
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(400, code, message)
    }

    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(404, code, message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(409, code, message)
    }

    pub fn service_unavailable(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(503, code, message)
    }

    pub fn internal(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(500, code, message)
    }

    fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RunError {}

impl From<io::Error> for RunError {
    fn from(error: io::Error) -> Self {
        Self::internal("io_error", error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum MessageRefs {
    #[default]
    Absent,
    Valid(Vec<String>),
    Invalid,
}

impl MessageRefs {
    pub fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }
}

impl Serialize for MessageRefs {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Absent | Self::Invalid => serializer.serialize_none(),
            Self::Valid(refs) => refs.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for MessageRefs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Value::Array(items) = Value::deserialize(deserializer)? else {
            return Ok(Self::Invalid);
        };

        let mut refs = Vec::with_capacity(items.len());
        for item in items {
            let Value::String(digest) = item else {
                return Ok(Self::Invalid);
            };
            refs.push(digest);
        }

        Ok(Self::Valid(refs))
    }
}

#[derive(Debug, Clone)]
pub struct RunInput {
    pub chat_id: String,
    pub request_id: String,
    pub messages: Vec<Value>,
    pub history: Option<Vec<String>>,
    pub selection: Option<Value>,
    pub trigger: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    #[serde(rename = "chatId")]
    pub chat_id: String,
    #[serde(rename = "requestId", default)]
    pub request_id: String,
    #[serde(default)]
    pub fingerprint: String,
    pub status: RunStatus,
    #[serde(rename = "createdAt", default)]
    pub created_at: i64,
    #[serde(rename = "finishedAt", skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<Value>>,
    #[serde(
        rename = "messageRefs",
        default,
        skip_serializing_if = "MessageRefs::is_absent"
    )]
    pub message_refs: MessageRefs,
    #[serde(flatten, default)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone)]
pub struct SettledRunSnapshot {
    pub record: RunRecord,
    pub events: Vec<Value>,
    pub tools: Vec<Value>,
}

/// Optional persistence hook allowing a session store to participate in run lifecycle.
pub trait RunSessionHook: Send + Sync {
    fn validate_and_restore<'a>(
        &'a self,
        _input: &'a mut RunInput,
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async { Ok(()) })
    }

    fn on_admission_publish<'a>(
        &'a self,
        _record: &'a RunRecord,
        _messages: &'a [Value],
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async { Ok(()) })
    }

    fn on_first_output(&self, _record: &RunRecord, _messages: &[Value]) {}

    fn on_run_settled<'a>(
        &'a self,
        _snapshot: &'a SettledRunSnapshot,
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async { Ok(()) })
    }

    fn on_close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }

    fn server_run_id<'a>(
        &'a self,
        _chat_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, RunError>> {
        Box::pin(async { Ok(None) })
    }
}

pub struct NoopSessionHook;

impl RunSessionHook for NoopSessionHook {}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
