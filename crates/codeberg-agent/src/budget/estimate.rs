//! Token estimation, canonical JSON serialization, and prompt message fingerprinting.

use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::types::{BudgetFileData, BudgetMessage, BudgetPart, BudgetRequest, BudgetToolOutput};

/// Estimate tokens using UTF-16 code units / 4 rounded up, matching `history-tokens.ts`.
pub fn estimate_tokens(text: &str) -> usize {
    text.encode_utf16().count().div_ceil(4)
}

/// Serialize a value to canonical JSON string (sorted keys from `serde_json::Map`).
pub fn canonical_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// Return the full lowercase SHA-256 hex digest of `text`.
pub fn sha256_hex(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// Estimate total provider-facing tokens including tool schemas and message framing.
pub fn estimate_request(request: &BudgetRequest) -> usize {
    let schema_tokens = estimate_schemas(request);
    let prompt_tokens: usize = request.prompt.iter().map(estimate_message).sum();

    schema_tokens + prompt_tokens
}

/// Estimate tokens occupied by tool schemas, response format, and tool choice.
pub fn estimate_schemas(request: &BudgetRequest) -> usize {
    estimate_tokens(&request_schemas_json(request))
}

/// Stable SHA-256 fingerprint for a request's schemas and tool options.
pub fn schema_key(request: &BudgetRequest) -> String {
    sha256_hex(&request_schemas_json(request))
}

/// Estimate tokens for a single message including its framing overhead (`+8`).
pub fn estimate_message(message: &BudgetMessage) -> usize {
    message.content.iter().map(part_tokens).sum::<usize>() + 8
}

/// Estimate tokens for one message part without message framing overhead.
pub fn part_tokens(part: &BudgetPart) -> usize {
    match part {
        BudgetPart::Text { text } | BudgetPart::Reasoning { text, .. } => estimate_tokens(text) + 2,
        BudgetPart::RedactedReasoning { data } => estimate_tokens(data) + 2,
        BudgetPart::ToolCall {
            tool_name, input, ..
        } => estimate_tokens(&format!("{tool_name}{}", canonical_json(input))) + 8,
        BudgetPart::ToolResult {
            tool_name, output, ..
        } => output_tokens(output) + estimate_tokens(tool_name) + 8,
        BudgetPart::File { media_type, data } | BudgetPart::ReasoningFile { media_type, data } => {
            file_tokens(media_type, data)
        }
        BudgetPart::Custom { value } | BudgetPart::ToolApprovalResponse { value } => {
            estimate_tokens(&canonical_json(value)) + 4
        }
    }
}

/// Hash a message ignoring ephemeral Anthropic `cacheControl` transport hints.
pub fn fingerprint_message(message: &BudgetMessage) -> String {
    let mut cleaned = message.clone();
    cleaned.provider_options = strip_anthropic_cache_control(cleaned.provider_options);

    sha256_hex(&canonical_json(&cleaned))
}

/// Compute per-message fingerprints across a prompt.
pub fn prompt_fingerprints(prompt: &[BudgetMessage]) -> Vec<String> {
    prompt.iter().map(fingerprint_message).collect()
}

/// Compute chained prefix hashes where entry `i` identifies `prompt[0..=i]`.
pub fn prefix_hashes(prompt: &[BudgetMessage]) -> Vec<String> {
    let mut previous = String::new();
    let mut out = Vec::with_capacity(prompt.len());

    for fp in prompt_fingerprints(prompt) {
        previous = sha256_hex(&format!("{previous}{fp}"));
        out.push(previous.clone());
    }

    out
}

fn request_schemas_json(request: &BudgetRequest) -> String {
    let obj = json!({
        "tools": request.tools,
        "responseFormat": request.response_format,
        "toolChoice": request.tool_choice,
    });

    canonical_json(&obj)
}

fn output_tokens(output: &BudgetToolOutput) -> usize {
    match output {
        BudgetToolOutput::Text { value } | BudgetToolOutput::ErrorText { value } => {
            estimate_tokens(value)
        }
        BudgetToolOutput::Json { value } | BudgetToolOutput::ErrorJson { value } => {
            estimate_tokens(&canonical_json(value))
        }
        BudgetToolOutput::ExecutionDenied { reason } => {
            estimate_tokens(reason.as_deref().unwrap_or("denied"))
        }
        BudgetToolOutput::Content { value } => value
            .iter()
            .map(|part| match part {
                BudgetPart::Text { text } => estimate_tokens(text),
                BudgetPart::File { media_type, data }
                | BudgetPart::ReasoningFile { media_type, data } => file_tokens(media_type, data),
                other => estimate_tokens(&canonical_json(other)),
            })
            .sum(),
    }
}

fn file_tokens(media_type: &str, data: &BudgetFileData) -> usize {
    if let BudgetFileData::Text { text } = data {
        return estimate_tokens(text);
    }

    let is_text_media = media_type == "text"
        || media_type.starts_with("text/")
        || media_type.starts_with("application/json")
        || media_type.starts_with("application/xml")
        || media_type.starts_with("application/javascript");

    if is_text_media {
        let bytes = match data {
            BudgetFileData::Base64 { data: b64 } => (b64.len() as f64 * 0.75).round() as usize,
            BudgetFileData::Bytes { byte_len } => *byte_len,
            BudgetFileData::Text { text } => text.len(),
        };

        return bytes.div_ceil(4);
    }

    if media_type == "image" || media_type.starts_with("image/") {
        1_500
    } else {
        4_000
    }
}

fn strip_anthropic_cache_control(options: Option<Value>) -> Option<Value> {
    let mut map = match options {
        Some(Value::Object(m)) => m,
        other => return other,
    };

    if let Some(Value::Object(mut anthropic)) = map.remove("anthropic") {
        anthropic.remove("cacheControl");

        if !anthropic.is_empty() {
            map.insert("anthropic".to_owned(), Value::Object(anthropic));
        }
    }

    if map.is_empty() {
        None
    } else {
        Some(Value::Object(map))
    }
}
