//! Adapts `genai::chat::ChatStream` into a cancellable `ModelEventStream`.

use std::collections::{BTreeMap, VecDeque};

use futures::{stream, StreamExt};
use genai::adapter::AdapterKind;
use genai::chat::{ChatStream, ChatStreamEvent, StreamEnd};
use tokio_util::sync::CancellationToken;

use crate::error::{classify_genai_error, LlmError};
use crate::genai_stream_thoughts::ThoughtTracker;
use crate::genai_stream_tools::{
    emit_remaining_tool_ends, emit_tool_ends, handle_tool_chunk, map_stop_reason, map_usage,
    OpenToolCall,
};
use crate::provider::ModelEventStream;
use crate::types::ModelEvent;

struct StreamState {
    stream: ChatStream,
    adapter_kind: AdapterKind,
    cancel: CancellationToken,
    pending: VecDeque<Result<ModelEvent, LlmError>>,
    next_id: usize,
    active_reasoning_id: Option<String>,
    active_text_id: Option<String>,
    thoughts: ThoughtTracker,
    open_tools: BTreeMap<String, OpenToolCall>,
    done: bool,
}

/// Converts a `genai` `ChatStream` into a normalized `ModelEventStream` with immediate cancellation.
pub fn into_model_event_stream(
    chat_stream: ChatStream,
    adapter_kind: AdapterKind,
    cancel: CancellationToken,
) -> ModelEventStream {
    let state = StreamState {
        stream: chat_stream,
        adapter_kind,
        cancel,
        pending: VecDeque::new(),
        next_id: 0,
        active_reasoning_id: None,
        active_text_id: None,
        thoughts: ThoughtTracker::default(),
        open_tools: BTreeMap::new(),
        done: false,
    };

    Box::pin(stream::unfold(state, |mut state| async move {
        loop {
            if let Some(item) = state.pending.pop_front() {
                return Some((item, state));
            }

            if state.done {
                return None;
            }

            let next = tokio::select! {
                biased;
                () = state.cancel.cancelled() => {
                    state.done = true;
                    return Some((Err(LlmError::Cancelled), state));
                }
                item = state.stream.next() => item,
            };

            match next {
                Some(Ok(event)) => state.handle_event(event),
                Some(Err(err)) => {
                    state.done = true;
                    return Some((Err(classify_genai_error(err)), state));
                }
                None => {
                    state.flush_open_blocks();

                    if state.adapter_kind == AdapterKind::Anthropic {
                        state.flush_captured_thoughts(None);
                    }

                    emit_remaining_tool_ends(
                        &mut state.open_tools,
                        &mut state.pending,
                        &mut state.thoughts.emitted_signatures,
                    );

                    if state.adapter_kind != AdapterKind::Anthropic {
                        state.flush_captured_thoughts(None);
                    }

                    state.done = true;
                }
            }
        }
    }))
}

impl StreamState {
    fn handle_event(&mut self, event: ChatStreamEvent) {
        match event {
            ChatStreamEvent::Start | ChatStreamEvent::Heartbeat => {}
            ChatStreamEvent::ThoughtSignatureChunk(chunk) => {
                self.thoughts
                    .on_signature_chunk(self.adapter_kind, chunk.content);
            }
            ChatStreamEvent::ReasoningChunk(chunk) => {
                self.close_text();

                if self.thoughts.should_split_reasoning(self.adapter_kind) {
                    self.close_reasoning();
                }

                let id = match self.active_reasoning_id.clone() {
                    Some(id) => id,
                    None => {
                        let id = alloc_block_id(&mut self.next_id, "reasoning");
                        self.active_reasoning_id = Some(id.clone());
                        self.pending
                            .push_back(Ok(ModelEvent::ReasoningStart { id: id.clone() }));
                        id
                    }
                };

                if !chunk.content.is_empty() {
                    self.thoughts.note_reasoning_text();
                    self.pending.push_back(Ok(ModelEvent::ReasoningDelta {
                        id,
                        delta: chunk.content,
                    }));
                }
            }
            ChatStreamEvent::Chunk(chunk) => {
                if self.active_reasoning_id.is_some() {
                    self.close_reasoning();
                }

                let id = match self.active_text_id.clone() {
                    Some(id) => id,
                    None => {
                        let id = alloc_block_id(&mut self.next_id, "text");
                        self.active_text_id = Some(id.clone());
                        self.pending
                            .push_back(Ok(ModelEvent::TextStart { id: id.clone() }));
                        id
                    }
                };

                if !chunk.content.is_empty() {
                    self.pending.push_back(Ok(ModelEvent::TextDelta {
                        id,
                        delta: chunk.content,
                    }));
                }
            }
            ChatStreamEvent::ToolCallChunk(chunk) => {
                self.close_reasoning();
                self.close_text();
                handle_tool_chunk(&mut self.open_tools, &mut self.pending, chunk.tool_call);
            }
            ChatStreamEvent::End(end) => {
                self.handle_end(end);
                self.done = true;
            }
        }
    }

    fn handle_end(&mut self, end: StreamEnd) {
        self.flush_open_blocks();

        if self.adapter_kind == AdapterKind::Anthropic {
            self.flush_captured_thoughts(end.captured_content.as_ref());
        }

        if let Some(final_calls) = end.captured_tool_calls() {
            emit_tool_ends(
                &mut self.open_tools,
                &mut self.pending,
                &mut self.thoughts.emitted_signatures,
                final_calls,
            );
        }

        emit_remaining_tool_ends(
            &mut self.open_tools,
            &mut self.pending,
            &mut self.thoughts.emitted_signatures,
        );

        if self.adapter_kind != AdapterKind::Anthropic {
            self.flush_captured_thoughts(end.captured_content.as_ref());
        }

        if let Some(usage) = end.captured_usage.as_ref().map(map_usage) {
            self.pending.push_back(Ok(ModelEvent::Usage(usage)));
        }

        let reason = map_stop_reason(end.captured_stop_reason.as_ref());
        self.pending.push_back(Ok(ModelEvent::Finish { reason }));
    }

    fn flush_captured_thoughts(&mut self, captured: Option<&genai::chat::MessageContent>) {
        let next_id = &mut self.next_id;
        self.thoughts
            .emit_captured_parts(captured, &mut self.pending, &mut |prefix| {
                alloc_block_id(next_id, prefix)
            });
        self.thoughts
            .flush_pending(&mut self.pending, &mut |prefix| {
                alloc_block_id(next_id, prefix)
            });
    }

    fn close_reasoning(&mut self) {
        let Some(id) = self.active_reasoning_id.take() else {
            return;
        };

        let signature = self.thoughts.take_for_reasoning_end(self.adapter_kind);
        self.pending
            .push_back(Ok(ModelEvent::ReasoningEnd { id, signature }));
    }

    fn close_text(&mut self) {
        if let Some(id) = self.active_text_id.take() {
            self.pending.push_back(Ok(ModelEvent::TextEnd { id }));
        }
    }

    fn flush_open_blocks(&mut self) {
        self.close_reasoning();
        self.close_text();
    }
}

fn alloc_block_id(next_id: &mut usize, prefix: &str) -> String {
    let id = format!("{prefix}-{}", *next_id);
    *next_id += 1;
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use genai::chat::MessageContent;
    use serde_json::json;

    #[test]
    fn handle_end_flushes_open_tools_when_captured_tool_calls_is_some_empty() {
        let mut open_tools = BTreeMap::new();
        open_tools.insert(
            "call_open".to_owned(),
            OpenToolCall {
                name: "grep".to_owned(),
                emitted_args: r#"{"pattern":"x"}"#.to_owned(),
                thought_signatures: Vec::new(),
            },
        );
        let mut pending = VecDeque::new();
        let mut emitted = Vec::new();
        let end = StreamEnd {
            captured_content: Some(MessageContent::from_text("text only")),
            ..StreamEnd::default()
        };

        assert!(matches!(end.captured_tool_calls().as_deref(), Some([])));

        if let Some(final_calls) = end.captured_tool_calls() {
            emit_tool_ends(&mut open_tools, &mut pending, &mut emitted, final_calls);
        }
        emit_remaining_tool_ends(&mut open_tools, &mut pending, &mut emitted);

        assert!(open_tools.is_empty());
        assert!(pending.iter().any(|ev| matches!(
            ev,
            Ok(ModelEvent::ToolCallEnd { id, name, arguments, .. })
                if id == "call_open" && name == "grep" && arguments == &json!({ "pattern": "x" })
        )));
    }
}
