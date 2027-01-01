//! Tool-call delta accumulation, usage mapping, and stop-reason normalization for `genai_stream`.

use std::collections::{BTreeMap, VecDeque};

use genai::chat::{StopReason, ToolCall, Usage};
use serde_json::Value;

use crate::error::LlmError;
use crate::types::{FinishReason, ModelEvent, TokenUsage};

pub(crate) struct OpenToolCall {
    pub name: String,
    pub emitted_args: String,
    pub thought_signatures: Vec<String>,
}

pub(crate) fn handle_tool_chunk(
    open_tools: &mut BTreeMap<String, OpenToolCall>,
    pending: &mut VecDeque<Result<ModelEvent, LlmError>>,
    call: ToolCall,
) {
    let id = call.call_id;
    let is_new = !open_tools.contains_key(&id);

    if is_new {
        open_tools.insert(
            id.clone(),
            OpenToolCall {
                name: call.fn_name.clone(),
                emitted_args: String::new(),
                thought_signatures: Vec::new(),
            },
        );
        pending.push_back(Ok(ModelEvent::ToolCallStart {
            id: id.clone(),
            name: call.fn_name.clone(),
        }));
    }

    let Some(entry) = open_tools.get_mut(&id) else {
        return;
    };

    if entry.name.is_empty() && !call.fn_name.is_empty() {
        entry.name = call.fn_name;
    }

    if let Some(sigs) = call.thought_signatures {
        merge_signatures(&mut entry.thought_signatures, &sigs);
    }

    let raw_args = match call.fn_arguments {
        Value::String(text) => text,
        Value::Null => String::new(),
        other => other.to_string(),
    };

    if raw_args.is_empty() {
        return;
    }

    let delta = raw_args
        .strip_prefix(&entry.emitted_args)
        .unwrap_or(&raw_args);

    if !delta.is_empty() {
        pending.push_back(Ok(ModelEvent::ToolCallDelta {
            id,
            delta: delta.to_owned(),
        }));
        entry.emitted_args = raw_args;
    }
}

pub(crate) fn emit_tool_ends(
    open_tools: &mut BTreeMap<String, OpenToolCall>,
    pending: &mut VecDeque<Result<ModelEvent, LlmError>>,
    emitted_signatures: &mut Vec<String>,
    final_calls: Vec<&ToolCall>,
) {
    for call in final_calls {
        let existing = open_tools.remove(&call.call_id);
        let mut thought_signatures = existing
            .as_ref()
            .map(|entry| entry.thought_signatures.clone())
            .unwrap_or_default();

        if let Some(sigs) = &call.thought_signatures {
            merge_signatures(&mut thought_signatures, sigs);
        }

        merge_signatures(emitted_signatures, &thought_signatures);

        let arguments = match &call.fn_arguments {
            Value::String(s) => parse_arguments(s),
            other => other.clone(),
        };

        if existing.is_none() {
            pending.push_back(Ok(ModelEvent::ToolCallStart {
                id: call.call_id.clone(),
                name: call.fn_name.clone(),
            }));
        }

        pending.push_back(Ok(ModelEvent::ToolCallEnd {
            id: call.call_id.clone(),
            name: call.fn_name.clone(),
            arguments,
            thought_signatures,
        }));
    }
}

pub(crate) fn emit_remaining_tool_ends(
    open_tools: &mut BTreeMap<String, OpenToolCall>,
    pending: &mut VecDeque<Result<ModelEvent, LlmError>>,
    emitted_signatures: &mut Vec<String>,
) {
    let ids: Vec<String> = open_tools.keys().cloned().collect();

    for id in ids {
        if let Some(entry) = open_tools.remove(&id) {
            merge_signatures(emitted_signatures, &entry.thought_signatures);

            let arguments = parse_arguments(&entry.emitted_args);
            pending.push_back(Ok(ModelEvent::ToolCallEnd {
                id,
                name: entry.name,
                arguments,
                thought_signatures: entry.thought_signatures,
            }));
        }
    }
}

pub(crate) fn map_usage(usage: &Usage) -> TokenUsage {
    let details = usage.prompt_tokens_details.as_ref();
    let completion = usage.completion_tokens_details.as_ref();

    TokenUsage {
        input_tokens: usage.prompt_tokens.unwrap_or(0).max(0) as u64,
        output_tokens: usage.completion_tokens.unwrap_or(0).max(0) as u64,
        cache_read_tokens: details.and_then(|d| d.cached_tokens).unwrap_or(0).max(0) as u64,
        cache_write_tokens: details
            .and_then(|d| d.cache_creation_tokens)
            .unwrap_or(0)
            .max(0) as u64,
        reasoning_tokens: completion
            .and_then(|d| d.reasoning_tokens)
            .unwrap_or(0)
            .max(0) as u64,
    }
}

pub(crate) fn map_stop_reason(reason: Option<&StopReason>) -> FinishReason {
    match reason {
        Some(StopReason::Completed(_) | StopReason::StopSequence(_)) => FinishReason::Stop,
        Some(StopReason::MaxTokens(_)) => FinishReason::Length,
        Some(StopReason::ToolCall(_)) => FinishReason::ToolCalls,
        Some(StopReason::ContentFilter(_)) => FinishReason::ContentFilter,
        Some(StopReason::Other(_)) | None => FinishReason::Other,
    }
}

fn merge_signatures(target: &mut Vec<String>, incoming: &[String]) {
    for sig in incoming {
        if !target.contains(sig) {
            target.push(sig.clone());
        }
    }
}

fn parse_arguments(raw: &str) -> Value {
    let trimmed = raw.trim();

    if trimmed.is_empty() {
        return Value::Object(serde_json::Map::new());
    }

    serde_json::from_str(trimmed).unwrap_or_else(|_| Value::String(raw.to_owned()))
}
