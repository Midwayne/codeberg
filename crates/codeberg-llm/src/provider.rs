//! Provider trait and stream collector folding `ModelEvent` into `ModelResponse`.

use std::collections::BTreeMap;
use std::pin::Pin;

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::error::LlmError;
use crate::types::{
    ContentBlock, FinishReason, ModelEvent, ModelRequest, ModelResponse, TokenUsage,
};

/// Boxed asynchronous stream of normalized model events.
pub type ModelEventStream = Pin<Box<dyn Stream<Item = Result<ModelEvent, LlmError>> + Send>>;

/// Abstraction implemented by live `genai`-backed providers and offline `DemoProvider`.
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Starts streaming normalized model events until completion, error, or cancellation.
    async fn stream(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError>;

    /// Executes a model call and collects all streamed events into a single response.
    async fn generate(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        let stream = self.stream(req, cancel.clone()).await?;
        collect_stream(stream, cancel).await
    }
}

/// Folds a `ModelEventStream` into a `ModelResponse`, honoring cancellation.
pub async fn collect_stream(
    mut stream: ModelEventStream,
    cancel: CancellationToken,
) -> Result<ModelResponse, LlmError> {
    let mut content: Vec<ContentBlock> = Vec::new();
    let mut reasoning_buffers: BTreeMap<String, String> = BTreeMap::new();
    let mut text_buffers: BTreeMap<String, String> = BTreeMap::new();
    let mut usage: Option<TokenUsage> = None;
    let mut finish_reason = FinishReason::Other;

    loop {
        let next = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(LlmError::Cancelled),
            item = stream.next() => item,
        };

        let Some(event_result) = next else {
            break;
        };

        let event = event_result?;

        match event {
            ModelEvent::ReasoningStart { id } => {
                reasoning_buffers.entry(id).or_default();
            }
            ModelEvent::ReasoningDelta { id, delta } => {
                reasoning_buffers.entry(id).or_default().push_str(&delta);
            }
            ModelEvent::ReasoningEnd { id, signature } => {
                let text = reasoning_buffers.remove(&id).unwrap_or_default();

                if !text.is_empty() || signature.is_some() {
                    content.push(ContentBlock::Reasoning { text, signature });
                }
            }
            ModelEvent::RedactedReasoning { data, index } => {
                insert_redacted_reasoning(&mut content, data, index);
            }
            ModelEvent::TextStart { id } => {
                text_buffers.entry(id).or_default();
            }
            ModelEvent::TextDelta { id, delta } => {
                text_buffers.entry(id).or_default().push_str(&delta);
            }
            ModelEvent::TextEnd { id } => {
                let text = text_buffers.remove(&id).unwrap_or_default();

                if !text.is_empty() {
                    content.push(ContentBlock::Text { text });
                }
            }
            ModelEvent::ToolCallStart { .. } | ModelEvent::ToolCallDelta { .. } => {}
            ModelEvent::ToolCallEnd {
                id,
                name,
                arguments,
                thought_signatures,
            } => {
                let normalized_args = match arguments {
                    Value::Null => Value::Object(serde_json::Map::new()),
                    other => other,
                };

                content.push(ContentBlock::ToolCall {
                    id,
                    name,
                    arguments: normalized_args,
                    thought_signatures,
                });
            }
            ModelEvent::Source { .. } => {}
            ModelEvent::Usage(u) => {
                usage = Some(u);
            }
            ModelEvent::Finish { reason } => {
                finish_reason = reason;
            }
        }
    }

    for (_, text) in reasoning_buffers {
        if !text.is_empty() {
            content.push(ContentBlock::Reasoning {
                text,
                signature: None,
            });
        }
    }

    for (_, text) in text_buffers {
        if !text.is_empty() {
            content.push(ContentBlock::Text { text });
        }
    }

    Ok(ModelResponse {
        content,
        finish_reason,
        usage,
    })
}

/// Inserts a `RedactedReasoning` block at its canonical thought-block index relative to existing
/// `Reasoning` / `RedactedReasoning` blocks, or appends it when `index` is `None`.
pub fn insert_redacted_reasoning(
    content: &mut Vec<ContentBlock>,
    data: String,
    index: Option<usize>,
) {
    let block = ContentBlock::RedactedReasoning { data };

    let Some(target) = index else {
        content.push(block);
        return;
    };

    let mut seen_thoughts = 0usize;
    let mut insert_at = content.len();

    for (pos, existing) in content.iter().enumerate() {
        let is_thought = matches!(
            existing,
            ContentBlock::Reasoning { .. } | ContentBlock::RedactedReasoning { .. }
        );

        if is_thought {
            if seen_thoughts == target {
                insert_at = pos;
                break;
            }

            seen_thoughts += 1;
        } else {
            insert_at = pos;
            break;
        }
    }

    content.insert(insert_at, block);
}
