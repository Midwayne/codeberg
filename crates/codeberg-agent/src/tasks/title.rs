//! Chat title generation task matching `agent/src/execution/tasks.ts`.

use codeberg_llm::{
    estimate_cost_usd, ContentBlock, LlmProvider, Message, ModelPricing, ModelRequest, ModelTarget,
    SystemBlock,
};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::prompts::CHAT_TITLE_SYSTEM;
use crate::stream_v1::UiStreamChunk;
pub use crate::tasks::title_parse::{
    is_short_question, short_question_title, title_from_reply, title_from_text, title_transcript,
    TitleMessage,
};
use crate::tasks::{TaskEmitter, TaskError, TaskUsage};

/// Maximum characters sent in the title prompt transcript.
pub const TITLE_TRANSCRIPT_CHARS: usize = 1_200;

/// Maximum output tokens reserved for title generation.
pub const TITLE_OUTPUT_TOKENS: u32 = 256;

/// Request payload for generating a chat sidebar title.
#[derive(Debug, Clone)]
pub struct TitleTask {
    pub target: ModelTarget,
    pub model_spec: String,
    pub pricing: Option<ModelPricing>,
    pub messages: Vec<TitleMessage>,
}

/// Executes the auxiliary chat-title task and emits `data-task-result` + `finish`.
pub async fn run_title_task(
    task: &TitleTask,
    provider: &dyn LlmProvider,
    emitter: &dyn TaskEmitter,
    cancel: CancellationToken,
) -> Result<Option<String>, TaskError> {
    let transcript: String = title_transcript(&task.messages)
        .chars()
        .take(TITLE_TRANSCRIPT_CHARS)
        .collect();
    let request = ModelRequest {
        target: task.target.clone(),
        system: vec![SystemBlock::new(CHAT_TITLE_SYSTEM)],
        messages: vec![Message::user_text(transcript)],
        tools: Vec::new(),
        reasoning_effort: None,
        max_tokens: Some(TITLE_OUTPUT_TOKENS),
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

    let title = title_from_reply(&raw_text);
    let data = match &title {
        Some(value) => json!({ "kind": "title", "title": value }),
        None => json!({ "kind": "title", "title": null }),
    };

    emitter
        .emit(UiStreamChunk::Data {
            kind: "task-result".to_owned(),
            id: None,
            transient: None,
            data,
        })
        .await;
    emitter
        .emit(UiStreamChunk::Finish {
            finish_reason: None,
            message_metadata: None,
        })
        .await;

    Ok(title)
}
