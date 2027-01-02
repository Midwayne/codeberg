//! Content-part and tool conversion helpers for `genai_request`.

use genai::adapter::AdapterKind;
use genai::chat::{
    Binary, CacheControl as GenaiCacheControl, ContentPart, Tool, ToolCall, ToolResponse,
};
use serde_json::Value;

use crate::error::LlmError;
use crate::types::{CacheControl, ContentBlock, ToolDefinition};

pub(crate) fn convert_user_parts(blocks: &[ContentBlock]) -> Result<Vec<ContentPart>, LlmError> {
    let mut parts = Vec::with_capacity(blocks.len());

    for block in blocks {
        match block {
            ContentBlock::Text { text } => parts.push(ContentPart::Text(text.clone())),
            ContentBlock::Image {
                media_type,
                data_base64,
                url,
            } => {
                let binary = match (data_base64, url) {
                    (Some(b64), _) => Binary::from_base64(media_type.clone(), b64.clone(), None),
                    (None, Some(remote)) => {
                        Binary::from_url(media_type.clone(), remote.clone(), None)
                    }
                    (None, None) => {
                        return Err(LlmError::Configuration(
                            "image content block requires either data_base64 or url".to_owned(),
                        ));
                    }
                };

                parts.push(ContentPart::Binary(binary));
            }
            ContentBlock::ToolResult {
                call_id,
                name,
                content,
                is_error,
            } => {
                parts.push(ContentPart::ToolResponse(build_tool_response(
                    call_id, name, content, *is_error,
                )));
            }
            ContentBlock::Reasoning { .. }
            | ContentBlock::RedactedReasoning { .. }
            | ContentBlock::ToolCall { .. } => {
                return Err(LlmError::Configuration(
                    "user messages cannot contain reasoning or tool-call blocks".to_owned(),
                ));
            }
        }
    }

    Ok(parts)
}

pub(crate) fn convert_assistant_parts(
    blocks: &[ContentBlock],
    adapter_kind: AdapterKind,
) -> Result<Vec<ContentPart>, LlmError> {
    let mut leading = Vec::new();
    let mut body = Vec::with_capacity(blocks.len());

    for block in blocks {
        match block {
            ContentBlock::Reasoning { text, signature } => {
                if adapter_kind == AdapterKind::Anthropic {
                    if let Some(sig) = signature {
                        leading.push(ContentPart::ThoughtSignature(sig.clone()));
                        leading.push(ContentPart::ReasoningContent(text.clone()));
                    }
                } else {
                    if let Some(sig) = signature {
                        leading.push(ContentPart::ThoughtSignature(sig.clone()));
                    }

                    if !text.is_empty() {
                        leading.push(ContentPart::ReasoningContent(text.clone()));
                    }
                }
            }
            ContentBlock::RedactedReasoning { data } => {
                leading.push(ContentPart::from_custom(
                    serde_json::json!({
                        "type": "redacted_thinking",
                        "data": data,
                    }),
                    None,
                ));
            }
            ContentBlock::Text { text } => {
                body.push(ContentPart::Text(text.clone()));
            }
            ContentBlock::ToolCall {
                id,
                name,
                arguments,
                thought_signatures,
            } => {
                let call = ToolCall {
                    call_id: id.clone(),
                    fn_name: name.clone(),
                    fn_arguments: arguments.clone(),
                    thought_signatures: (!thought_signatures.is_empty())
                        .then(|| thought_signatures.clone()),
                };

                body.push(ContentPart::ToolCall(call));
            }
            ContentBlock::Image { .. } | ContentBlock::ToolResult { .. } => {
                return Err(LlmError::Configuration(
                    "assistant messages cannot contain image or tool-result blocks".to_owned(),
                ));
            }
        }
    }

    leading.extend(body);
    Ok(leading)
}

pub(crate) fn convert_tool_parts(blocks: &[ContentBlock]) -> Result<Vec<ContentPart>, LlmError> {
    let mut parts = Vec::with_capacity(blocks.len());

    for block in blocks {
        match block {
            ContentBlock::ToolResult {
                call_id,
                name,
                content,
                is_error,
            } => {
                parts.push(ContentPart::ToolResponse(build_tool_response(
                    call_id, name, content, *is_error,
                )));
            }
            ContentBlock::Text { text } => parts.push(ContentPart::Text(text.clone())),
            _ => {
                return Err(LlmError::Configuration(
                    "tool messages may only contain tool-result or text blocks".to_owned(),
                ));
            }
        }
    }

    Ok(parts)
}

pub(crate) fn convert_tool(def: &ToolDefinition) -> Tool {
    let mut tool = Tool::new(def.name.clone()).with_schema(def.input_schema.clone());

    if let Some(description) = &def.description {
        tool = tool.with_description(description.clone());
    }

    if let Some(cc) = def.cache_control {
        tool = tool.with_cache_control(map_cache_control(cc));
    }

    if let Some(strict) = def.strict {
        tool = tool.with_strict(strict);
    }

    tool
}

pub(crate) fn map_cache_control(cc: CacheControl) -> GenaiCacheControl {
    match cc {
        CacheControl::Ephemeral => GenaiCacheControl::Ephemeral,
        CacheControl::Ephemeral5m => GenaiCacheControl::Ephemeral5m,
        CacheControl::Ephemeral1h => GenaiCacheControl::Ephemeral1h,
        CacheControl::Ephemeral24h => GenaiCacheControl::Ephemeral24h,
    }
}

fn build_tool_response(
    call_id: &str,
    name: &Option<String>,
    content: &Value,
    is_error: bool,
) -> ToolResponse {
    let serialized = if is_error {
        serde_json::json!({ "error": content }).to_string()
    } else {
        match content {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }
    };

    let mut response = ToolResponse::new(call_id.to_owned(), serialized);

    if let Some(fn_name) = name {
        response = response.with_fn_name(fn_name.clone());
    }

    response
}
