//! Auxiliary theme generation task matching `agent/src/execution/tasks.ts`.

use codeberg_llm::{
    estimate_cost_usd, ContentBlock, LlmProvider, Message, ModelPricing, ModelRequest, ModelTarget,
    SystemBlock,
};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::stream_v1::UiStreamChunk;
pub use crate::tasks::theme_parse::theme_from_reply;
use crate::tasks::theme_prompt::{theme_prompt, theme_system_prompt};
use crate::tasks::{TaskEmitter, TaskError, TaskUsage};

/// Maximum output tokens reserved for theme generation.
pub const THEME_OUTPUT_TOKENS: u32 = 8_192;

/// Maximum theme description prompt length in characters.
pub const MAX_THEME_PROMPT: usize = 600;

/// Maximum serialized size of a base theme object being modified.
pub const MAX_BASE_CHARS: usize = 160_000;

/// Validated theme generation request.
#[derive(Debug, Clone)]
pub struct ThemeRequest {
    pub prompt: String,
    pub animated: bool,
    pub base: Option<Value>,
}

/// Request payload for executing the auxiliary theme task.
#[derive(Debug, Clone)]
pub struct ThemeTask {
    pub target: ModelTarget,
    pub model_spec: String,
    pub pricing: Option<ModelPricing>,
    pub request: ThemeRequest,
}

/// Executes the auxiliary theme task and emits `data-task-result` + `finish`.
pub async fn run_theme_task(
    task: &ThemeTask,
    provider: &dyn LlmProvider,
    emitter: &dyn TaskEmitter,
    cancel: CancellationToken,
) -> Result<Value, TaskError> {
    validate_theme_request(&task.request)?;

    let request = ModelRequest {
        target: task.target.clone(),
        system: vec![SystemBlock::new(theme_system_prompt())],
        messages: vec![Message::user_text(theme_prompt(&task.request))],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: Some(THEME_OUTPUT_TOKENS),
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let response = provider.generate(request, cancel).await?;
    let raw_text = response
        .content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("");

    if let Some(usage) = response.usage {
        let cost_usd = task
            .pricing
            .as_ref()
            .and_then(|pricing| estimate_cost_usd(&usage, pricing));
        emitter
            .on_usage(TaskUsage {
                model_spec: task.model_spec.clone(),
                usage,
                cost_usd,
            })
            .await;
    }

    let theme = theme_from_reply(&raw_text)?;

    emitter
        .emit(UiStreamChunk::Data {
            kind: "task-result".to_owned(),
            id: None,
            transient: None,
            data: json!({ "kind": "theme", "theme": theme }),
        })
        .await;
    emitter
        .emit(UiStreamChunk::Finish {
            finish_reason: None,
            message_metadata: None,
        })
        .await;

    Ok(theme)
}

fn validate_theme_request(req: &ThemeRequest) -> Result<(), TaskError> {
    let prompt_text = req.prompt.trim();

    if prompt_text.is_empty() {
        return Err(TaskError::InvalidRequest(
            "Describe the theme you want.".to_owned(),
        ));
    }

    if prompt_text.chars().count() > MAX_THEME_PROMPT {
        return Err(TaskError::InvalidRequest(format!(
            "Keep the description to at most {MAX_THEME_PROMPT} characters."
        )));
    }

    if let Some(base) = &req.base {
        if !base.is_object() {
            return Err(TaskError::InvalidRequest(
                "Send the theme to change as an object.".to_owned(),
            ));
        }

        let serialized = serde_json::to_string(base).unwrap_or_default();

        if serialized.chars().count() > MAX_BASE_CHARS {
            return Err(TaskError::InvalidRequest(
                "The theme to change is too large.".to_owned(),
            ));
        }
    }

    Ok(())
}
