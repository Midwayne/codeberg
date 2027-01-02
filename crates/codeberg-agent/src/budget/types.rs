//! Provider-independent request, message, and usage types for budgeting.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Message role in a budgeted prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BudgetRole {
    System,
    User,
    Assistant,
    Tool,
}

/// Payload data inside a file part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum BudgetFileData {
    Text { text: String },
    Base64 { data: String },
    Bytes { byte_len: usize },
}

/// Tool result output payload modeled after `LanguageModelV4ToolResultOutput`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum BudgetToolOutput {
    Text { value: String },
    ErrorText { value: String },
    Json { value: Value },
    ErrorJson { value: Value },
    ExecutionDenied { reason: Option<String> },
    Content { value: Vec<BudgetPart> },
}

/// One message part inside a `BudgetMessage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum BudgetPart {
    Text {
        text: String,
    },
    Reasoning {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    RedactedReasoning {
        data: String,
    },
    ToolCall {
        tool_call_id: String,
        tool_name: String,
        input: Value,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        thought_signatures: Vec<String>,
    },
    ToolResult {
        tool_call_id: String,
        tool_name: String,
        output: BudgetToolOutput,
    },
    File {
        media_type: String,
        data: BudgetFileData,
    },
    ReasoningFile {
        media_type: String,
        data: BudgetFileData,
    },
    Custom {
        value: Value,
    },
    ToolApprovalResponse {
        value: Value,
    },
}

/// One message inside a `BudgetRequest`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetMessage {
    pub role: BudgetRole,
    pub content: Vec<BudgetPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<Value>,
}

/// Complete provider-facing request measured by the budgeter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BudgetRequest {
    pub prompt: Vec<BudgetMessage>,
    #[serde(default)]
    pub tools: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_format: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<usize>,
}

/// Provider-reported token counts from a completed response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUsage {
    pub input_total: Option<usize>,
    pub cache_read: Option<usize>,
    pub cache_write: Option<usize>,
    pub output_total: Option<usize>,
}
