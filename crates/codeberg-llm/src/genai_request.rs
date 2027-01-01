//! Converts `ModelRequest` values into `genai` `ChatRequest` and `ChatOptions`.

use genai::adapter::AdapterKind;
use genai::chat::{
    ChatMessage, ChatOptions, ChatRequest, ChatResponseFormat, ChatRole, JsonSpec, MessageContent,
    MessageOptions, ReasoningEffort as GenaiReasoningEffort,
};
use genai::Headers;

use crate::error::LlmError;
use crate::genai_parts::{
    convert_assistant_parts, convert_tool, convert_tool_parts, convert_user_parts,
    map_cache_control,
};
use crate::types::{Message, ModelRequest, ReasoningEffort, Role, SystemBlock};

/// Builds `(ChatRequest, ChatOptions)` preserving prompt cache hints, thought signatures,
/// tool definitions, reasoning effort, structured output schema, and custom headers.
pub fn build_genai_request(
    req: &ModelRequest,
    adapter_kind: AdapterKind,
    extra_headers: Headers,
) -> Result<(ChatRequest, ChatOptions), LlmError> {
    let mut chat_req = ChatRequest::default();
    let preserve_system_blocks = matches!(adapter_kind, AdapterKind::Anthropic)
        || req.system.iter().any(|b| b.cache_control.is_some());

    if preserve_system_blocks {
        for block in &req.system {
            chat_req.messages.push(convert_system_block(block));
        }
    } else if !req.system.is_empty() {
        let combined = req
            .system
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");

        chat_req.system = Some(combined);
    }

    for message in &req.messages {
        chat_req
            .messages
            .push(convert_message(message, adapter_kind)?);
    }

    if !req.tools.is_empty() {
        let tools = req.tools.iter().map(convert_tool).collect::<Vec<_>>();
        chat_req.tools = Some(tools);
    }

    let options = build_chat_options(req, extra_headers);

    Ok((chat_req, options))
}

fn convert_system_block(block: &SystemBlock) -> ChatMessage {
    let mut msg = ChatMessage::system(block.text.clone());

    if let Some(cc) = block.cache_control {
        msg = msg.with_options(MessageOptions::default().with_cache_control(map_cache_control(cc)));
    }

    msg
}

fn convert_message(message: &Message, adapter_kind: AdapterKind) -> Result<ChatMessage, LlmError> {
    let mut msg = match message.role {
        Role::User => ChatMessage::user(MessageContent::from_parts(convert_user_parts(
            &message.content,
        )?)),
        Role::Assistant => ChatMessage::assistant(MessageContent::from_parts(
            convert_assistant_parts(&message.content, adapter_kind)?,
        )),
        Role::Tool => ChatMessage::new(
            ChatRole::Tool,
            MessageContent::from_parts(convert_tool_parts(&message.content)?),
        ),
    };

    if let Some(cc) = message.cache_control {
        msg = msg.with_options(MessageOptions::default().with_cache_control(map_cache_control(cc)));
    }

    Ok(msg)
}

fn build_chat_options(req: &ModelRequest, extra_headers: Headers) -> ChatOptions {
    let mut options = ChatOptions::default()
        .with_capture_usage(true)
        .with_capture_content(true)
        .with_capture_reasoning_content(true)
        .with_capture_tool_calls(true);

    if let Some(max_tokens) = req.max_tokens {
        options = options.with_max_tokens(max_tokens);
    }

    if let Some(temperature) = req.temperature {
        options = options.with_temperature(temperature);
    }

    if let Some(effort) = req.reasoning_effort.and_then(map_reasoning_effort) {
        options = options.with_reasoning_effort(effort);
    }

    if let Some(format) = &req.response_format {
        let mut spec = JsonSpec::new(format.name.clone(), format.schema.clone());

        if let Some(description) = &format.description {
            spec = spec.with_description(description.clone());
        }

        options = options.with_response_format(ChatResponseFormat::JsonSpec(spec));
    }

    if let Some(cc) = req.cache_control {
        options = options.with_cache_control(map_cache_control(cc));
    }

    if let Some(key) = &req.prompt_cache_key {
        options = options.with_prompt_cache_key(key.clone());
    }

    if extra_headers.iter().next().is_some() {
        options = options.with_extra_headers(extra_headers);
    }

    options
}

fn map_reasoning_effort(effort: ReasoningEffort) -> Option<GenaiReasoningEffort> {
    match effort {
        ReasoningEffort::ProviderDefault => None,
        ReasoningEffort::None => Some(GenaiReasoningEffort::Zero),
        ReasoningEffort::Minimal => Some(GenaiReasoningEffort::Minimal),
        ReasoningEffort::Low => Some(GenaiReasoningEffort::Low),
        ReasoningEffort::Medium => Some(GenaiReasoningEffort::Medium),
        ReasoningEffort::High => Some(GenaiReasoningEffort::High),
        ReasoningEffort::XHigh => Some(GenaiReasoningEffort::XHigh),
        ReasoningEffort::Max => Some(GenaiReasoningEffort::Max),
    }
}
