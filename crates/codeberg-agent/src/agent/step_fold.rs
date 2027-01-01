//! Folds normalized `ModelEvent`s into `UiStreamChunk`s and partial assistant content.

use std::collections::BTreeMap;

use codeberg_llm::{ContentBlock, FinishReason, ModelEvent, TokenUsage};
use serde_json::{Map, Value};

use crate::agent::parallel_tools::PendingToolCall;
use crate::agent::results::AgentEventSink;
use crate::stream_v1::UiStreamChunk;

/// Accumulator bridging provider `ModelEvent`s to UI chunks and assistant blocks.
pub struct StreamFold {
    pub content: Vec<ContentBlock>,
    pub full_text: String,
    pub tool_calls: Vec<PendingToolCall>,
    pub usage: Option<TokenUsage>,
    pub finish_reason: FinishReason,
    reasoning_buffers: BTreeMap<String, String>,
    text_buffers: BTreeMap<String, String>,
}

impl Default for StreamFold {
    fn default() -> Self {
        Self {
            content: Vec::new(),
            full_text: String::new(),
            tool_calls: Vec::new(),
            usage: None,
            finish_reason: FinishReason::Other,
            reasoning_buffers: BTreeMap::new(),
            text_buffers: BTreeMap::new(),
        }
    }
}

impl StreamFold {
    /// Emits matching UI stream chunk(s) and records content blocks for one model event.
    pub async fn apply(&mut self, event: ModelEvent, sink: &dyn AgentEventSink) {
        match event {
            ModelEvent::ReasoningStart { id } => {
                self.reasoning_buffers.entry(id.clone()).or_default();
                let chunk = UiStreamChunk::ReasoningStart {
                    id,
                    provider_metadata: None,
                };
                sink.on_chunk(chunk).await;
            }
            ModelEvent::ReasoningDelta { id, delta } => {
                self.reasoning_buffers
                    .entry(id.clone())
                    .or_default()
                    .push_str(&delta);
                let chunk = UiStreamChunk::ReasoningDelta {
                    id,
                    delta,
                    provider_metadata: None,
                };
                sink.on_chunk(chunk).await;
            }
            ModelEvent::ReasoningEnd { id, signature } => {
                let text = self.reasoning_buffers.remove(&id).unwrap_or_default();
                self.push_reasoning(id, text, signature, sink).await;
            }
            ModelEvent::RedactedReasoning { data } => {
                self.content.push(ContentBlock::RedactedReasoning { data });
            }
            ModelEvent::TextStart { id } => {
                self.text_buffers.entry(id.clone()).or_default();
                let chunk = UiStreamChunk::TextStart {
                    id,
                    provider_metadata: None,
                };
                sink.on_chunk(chunk).await;
            }
            ModelEvent::TextDelta { id, delta } => {
                self.full_text.push_str(&delta);
                self.text_buffers
                    .entry(id.clone())
                    .or_default()
                    .push_str(&delta);
                let chunk = UiStreamChunk::TextDelta {
                    id,
                    delta,
                    provider_metadata: None,
                };
                sink.on_chunk(chunk).await;
            }
            ModelEvent::TextEnd { id } => {
                let text = self.text_buffers.remove(&id).unwrap_or_default();
                self.push_text(id, text, sink).await;
            }
            ModelEvent::ToolCallStart { .. } | ModelEvent::ToolCallDelta { .. } => {}
            ModelEvent::ToolCallEnd {
                id,
                name,
                arguments,
                thought_signatures,
            } => {
                let input = match arguments {
                    Value::Null => Value::Object(Map::new()),
                    other => other,
                };

                self.tool_calls.push(PendingToolCall {
                    id: id.clone(),
                    name: name.clone(),
                    arguments: input.clone(),
                });
                self.content.push(ContentBlock::ToolCall {
                    id: id.clone(),
                    name: name.clone(),
                    arguments: input.clone(),
                    thought_signatures,
                });

                let chunk = UiStreamChunk::ToolInputAvailable {
                    tool_call_id: id,
                    tool_name: name,
                    input,
                    dynamic: None,
                    provider_executed: None,
                    title: None,
                    tool_metadata: None,
                    provider_metadata: None,
                };
                sink.on_chunk(chunk).await;
            }
            ModelEvent::Source { url, title } => {
                let chunk = UiStreamChunk::SourceUrl {
                    source_id: url.clone(),
                    url,
                    title,
                    provider_metadata: None,
                };
                sink.on_chunk(chunk).await;
            }
            ModelEvent::Usage(usage) => self.usage = Some(usage),
            ModelEvent::Finish { reason } => self.finish_reason = reason,
        }
    }

    /// Closes any reasoning or text blocks still open on stream abort or failure.
    pub async fn close_open_blocks(&mut self, sink: &dyn AgentEventSink) {
        let reasoning = std::mem::take(&mut self.reasoning_buffers);

        for (id, text) in reasoning {
            self.push_reasoning(id, text, None, sink).await;
        }

        let texts = std::mem::take(&mut self.text_buffers);

        for (id, text) in texts {
            self.push_text(id, text, sink).await;
        }
    }

    async fn push_reasoning(
        &mut self,
        id: String,
        text: String,
        signature: Option<String>,
        sink: &dyn AgentEventSink,
    ) {
        if !text.is_empty() || signature.is_some() {
            self.content
                .push(ContentBlock::Reasoning { text, signature });
        }

        sink.on_chunk(UiStreamChunk::ReasoningEnd {
            id,
            provider_metadata: None,
        })
        .await;
    }

    async fn push_text(&mut self, id: String, text: String, sink: &dyn AgentEventSink) {
        if !text.is_empty() {
            self.content.push(ContentBlock::Text { text });
        }

        sink.on_chunk(UiStreamChunk::TextEnd {
            id,
            citations: None,
            provider_metadata: None,
        })
        .await;
    }
}
