//! Auxiliary single-shot text generation task matching `execution/tasks.ts`.

use codeberg_llm::{
    estimate_cost_usd, ContentBlock, LlmProvider, Message, ModelPricing, ModelRequest, ModelTarget,
    ReasoningEffort, SystemBlock,
};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::stream_v1::UiStreamChunk;
use crate::tasks::{TaskEmitter, TaskError, TaskUsage};

/// Request payload for a single-shot generation task.
#[derive(Debug, Clone)]
pub struct GenerateTask {
    pub target: ModelTarget,
    pub model_spec: String,
    pub pricing: Option<ModelPricing>,
    pub system: Option<String>,
    pub prompt: String,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub max_output_tokens: Option<u32>,
}

/// Executes a single-shot generation task and emits `data-task-result` + `finish`.
pub async fn run_generate_task(
    task: &GenerateTask,
    provider: &dyn LlmProvider,
    emitter: &dyn TaskEmitter,
    cancel: CancellationToken,
) -> Result<String, TaskError> {
    let system = task
        .system
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| vec![SystemBlock::new(s)])
        .unwrap_or_default();

    let request = ModelRequest {
        target: task.target.clone(),
        system,
        messages: vec![Message::user_text(task.prompt.clone())],
        tools: Vec::new(),
        reasoning_effort: task.reasoning_effort,
        max_tokens: task.max_output_tokens,
        temperature: None,
        response_format: None,
        cache_control: None,
        prompt_cache_key: None,
    };

    let response = provider.generate(request, cancel).await?;
    let text = response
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

    emitter
        .emit(UiStreamChunk::Data {
            kind: "task-result".to_owned(),
            id: None,
            transient: None,
            data: json!({ "kind": "generate", "text": text }),
        })
        .await;
    emitter
        .emit(UiStreamChunk::Finish {
            finish_reason: None,
            message_metadata: None,
        })
        .await;

    Ok(text)
}
