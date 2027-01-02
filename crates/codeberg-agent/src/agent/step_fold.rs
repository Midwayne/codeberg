//! Folds normalized `ModelEvent`s into `UiStreamChunk`s and partial assistant content.

use std::collections::BTreeMap;

use codeberg_llm::{insert_redacted_reasoning, ContentBlock, FinishReason, ModelEvent, TokenUsage};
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
                if !self.reasoning_buffers.contains_key(&id) {
                    self.reasoning_buffers.insert(id.clone(), String::new());
                    sink.on_chunk(UiStreamChunk::ReasoningStart {
                        id: id.clone(),
                        provider_metadata: None,
                    })
                    .await;
                }

                self.reasoning_buffers
                    .entry(id.clone())
                    .or_default()
                    .push_str(&delta);
                sink.on_chunk(UiStreamChunk::ReasoningDelta {
                    id,
                    delta,
                    provider_metadata: None,
                })
                .await;
            }
            ModelEvent::ReasoningEnd { id, signature } => {
                let text = self.reasoning_buffers.remove(&id).unwrap_or_default();
                self.push_reasoning(id, text, signature, sink).await;
            }
            ModelEvent::RedactedReasoning { data, index } => {
                insert_redacted_reasoning(&mut self.content, data, index);
            }
            ModelEvent::TextStart { id } => {
                self.text_buffers.entry(id.clone()).or_default();
                sink.on_chunk(UiStreamChunk::TextStart {
                    id,
                    provider_metadata: None,
                })
                .await;
            }
            ModelEvent::TextDelta { id, delta } => {
                if !self.text_buffers.contains_key(&id) {
                    self.text_buffers.insert(id.clone(), String::new());
                    sink.on_chunk(UiStreamChunk::TextStart {
                        id: id.clone(),
                        provider_metadata: None,
                    })
                    .await;
                }

                self.full_text.push_str(&delta);
                self.text_buffers
                    .entry(id.clone())
                    .or_default()
                    .push_str(&delta);
                sink.on_chunk(UiStreamChunk::TextDelta {
                    id,
                    delta,
                    provider_metadata: None,
                })
                .await;
            }
            ModelEvent::TextEnd { id } => {
                let text = self.text_buffers.remove(&id).unwrap_or_default();
                self.push_text(id, text, sink).await;
            }
            ModelEvent::ToolCallStart { id, name } => {
                sink.on_chunk(UiStreamChunk::ToolInputStart {
                    tool_call_id: id,
                    tool_name: name,
                    input_encoding: None,
                    title: None,
                    tool_metadata: None,
                    dynamic: None,
                    provider_executed: None,
                    provider_metadata: None,
                })
                .await;
            }
            ModelEvent::ToolCallDelta { id, delta } => {
                sink.on_chunk(UiStreamChunk::ToolInputDelta {
                    tool_call_id: id,
                    input_text_delta: delta,
                })
                .await;
            }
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
