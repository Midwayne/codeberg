//! Strongly typed UI Message Stream v1 chunks matching `session_store::reconstruct_stream`.

use serde_json::Value;

/// Every UI Message Stream v1 chunk handled by `backend/src/session_store/reconstruct_*.rs`.
///
/// Field names match the camelCase wire format emitted by AI SDK v6 / `codeberg-d`.
/// Custom `data-<kind>` chunks serialize with `"type": "data-<kind>"` via `serde_wire`.
#[derive(Debug, Clone, PartialEq)]
pub enum UiStreamChunk {
    Start {
        message_id: Option<String>,
        message_metadata: Option<Value>,
    },
    StartStep,
    ReasoningStart {
        id: String,
        provider_metadata: Option<Value>,
    },
    ReasoningDelta {
        id: String,
        delta: String,
        provider_metadata: Option<Value>,
    },
    ReasoningEnd {
        id: String,
        provider_metadata: Option<Value>,
    },
    TextStart {
        id: String,
        provider_metadata: Option<Value>,
    },
    TextDelta {
        id: String,
        delta: String,
        provider_metadata: Option<Value>,
    },
    TextEnd {
        id: String,
        citations: Option<Value>,
        provider_metadata: Option<Value>,
    },
    ToolInputStart {
        tool_call_id: String,
        tool_name: String,
        input_encoding: Option<String>,
        title: Option<String>,
        tool_metadata: Option<Value>,
        dynamic: Option<bool>,
        provider_executed: Option<bool>,
        provider_metadata: Option<Value>,
    },
    ToolInputDelta {
        tool_call_id: String,
        input_text_delta: String,
    },
    ToolInputAvailable {
        tool_call_id: String,
        tool_name: String,
        input: Value,
        dynamic: Option<bool>,
        provider_executed: Option<bool>,
        title: Option<String>,
        tool_metadata: Option<Value>,
        provider_metadata: Option<Value>,
    },
    ToolInputError {
        tool_call_id: String,
        tool_name: String,
        input: Option<Value>,
        error_text: String,
        dynamic: Option<bool>,
        provider_executed: Option<bool>,
        title: Option<String>,
        tool_metadata: Option<Value>,
        provider_metadata: Option<Value>,
    },
    ToolOutputAvailable {
        tool_call_id: String,
        output: Value,
        preliminary: Option<bool>,
        dynamic: Option<bool>,
        provider_executed: Option<bool>,
        tool_metadata: Option<Value>,
        provider_metadata: Option<Value>,
    },
    ToolOutputError {
        tool_call_id: String,
        error_text: String,
        dynamic: Option<bool>,
        provider_executed: Option<bool>,
        tool_metadata: Option<Value>,
        provider_metadata: Option<Value>,
    },
    ToolApprovalRequest {
        tool_call_id: String,
        approval_id: String,
        approval_descriptor: Option<Value>,
        input_schema_input: Option<Value>,
        reason: Option<String>,
        is_automatic: Option<bool>,
        signature: Option<Value>,
    },
    ToolApprovalResponse {
        approval_id: String,
        approved: bool,
        reason: Option<String>,
        provider_executed: Option<bool>,
        provider_metadata: Option<Value>,
    },
    ToolOutputDenied {
        tool_call_id: String,
    },
    SourceUrl {
        source_id: String,
        url: String,
        title: Option<String>,
        provider_metadata: Option<Value>,
    },
    SourceDocument {
        source_id: String,
        media_type: String,
        title: String,
        filename: Option<String>,
        provider_metadata: Option<Value>,
    },
    File {
        url: String,
        media_type: String,
        provider_metadata: Option<Value>,
    },
    ReasoningFile {
        url: String,
        media_type: String,
        provider_metadata: Option<Value>,
    },
    Custom {
        kind: String,
        provider_metadata: Option<Value>,
    },
    SteeringMessage {
        id: Option<String>,
        parts: Vec<Value>,
    },
    Data {
        /// Suffix after `"data-"` on the wire (e.g. `"task-result"` for `"data-task-result"`).
        kind: String,
        id: Option<String>,
        transient: Option<bool>,
        data: Value,
    },
    FinishStep,
    Finish {
        finish_reason: Option<String>,
        message_metadata: Option<Value>,
    },
    Error {
        error_text: String,
    },
    Abort {
        reason: Option<String>,
    },
    MessageMetadata {
        message_metadata: Value,
    },
    ResetStep,
}

impl UiStreamChunk {
    /// Returns the wire `"type"` value (e.g. `"text-delta"` or `"data-task-result"`).
    pub fn wire_type(&self) -> String {
        match self {
            Self::Start { .. } => "start".to_owned(),
            Self::StartStep => "start-step".to_owned(),
            Self::ReasoningStart { .. } => "reasoning-start".to_owned(),
            Self::ReasoningDelta { .. } => "reasoning-delta".to_owned(),
            Self::ReasoningEnd { .. } => "reasoning-end".to_owned(),
            Self::TextStart { .. } => "text-start".to_owned(),
            Self::TextDelta { .. } => "text-delta".to_owned(),
            Self::TextEnd { .. } => "text-end".to_owned(),
            Self::ToolInputStart { .. } => "tool-input-start".to_owned(),
            Self::ToolInputDelta { .. } => "tool-input-delta".to_owned(),
            Self::ToolInputAvailable { .. } => "tool-input-available".to_owned(),
            Self::ToolInputError { .. } => "tool-input-error".to_owned(),
            Self::ToolOutputAvailable { .. } => "tool-output-available".to_owned(),
            Self::ToolOutputError { .. } => "tool-output-error".to_owned(),
            Self::ToolApprovalRequest { .. } => "tool-approval-request".to_owned(),
            Self::ToolApprovalResponse { .. } => "tool-approval-response".to_owned(),
            Self::ToolOutputDenied { .. } => "tool-output-denied".to_owned(),
            Self::SourceUrl { .. } => "source-url".to_owned(),
            Self::SourceDocument { .. } => "source-document".to_owned(),
            Self::File { .. } => "file".to_owned(),
            Self::ReasoningFile { .. } => "reasoning-file".to_owned(),
            Self::Custom { .. } => "custom".to_owned(),
            Self::SteeringMessage { .. } => "steering-message".to_owned(),
            Self::Data { kind, .. } => format!("data-{kind}"),
            Self::FinishStep => "finish-step".to_owned(),
            Self::Finish { .. } => "finish".to_owned(),
            Self::Error { .. } => "error".to_owned(),
            Self::Abort { .. } => "abort".to_owned(),
            Self::MessageMetadata { .. } => "message-metadata".to_owned(),
            Self::ResetStep => "reset-step".to_owned(),
        }
    }
}
