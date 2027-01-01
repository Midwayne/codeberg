//! Adapts `genai::chat::ChatStream` into a cancellable `ModelEventStream`.

use std::collections::{BTreeMap, VecDeque};

use futures::{stream, StreamExt};
use genai::chat::{ChatStream, ChatStreamEvent, StreamEnd};
use tokio_util::sync::CancellationToken;

use crate::error::{classify_genai_error, LlmError};
use crate::genai_stream_tools::{
    emit_remaining_tool_ends, emit_tool_ends, handle_tool_chunk, map_stop_reason, map_usage,
    OpenToolCall,
};
use crate::provider::ModelEventStream;
use crate::types::ModelEvent;

struct StreamState {
    stream: ChatStream,
    cancel: CancellationToken,
    pending: VecDeque<Result<ModelEvent, LlmError>>,
    next_id: usize,
    active_reasoning_id: Option<String>,
    active_text_id: Option<String>,
    pending_signature: Option<String>,
    open_tools: BTreeMap<String, OpenToolCall>,
    done: bool,
}

/// Converts a `genai` `ChatStream` into a normalized `ModelEventStream` with immediate cancellation.
pub fn into_model_event_stream(
    chat_stream: ChatStream,
    cancel: CancellationToken,
) -> ModelEventStream {
    let state = StreamState {
        stream: chat_stream,
        cancel,
        pending: VecDeque::new(),
        next_id: 0,
        active_reasoning_id: None,
        active_text_id: None,
        pending_signature: None,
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
                    state.done = true;
                }
            }
        }
    }))
}

impl StreamState {
    fn alloc_id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn handle_event(&mut self, event: ChatStreamEvent) {
        match event {
            ChatStreamEvent::Start | ChatStreamEvent::Heartbeat => {}
            ChatStreamEvent::ThoughtSignatureChunk(chunk) => {
                if !chunk.content.is_empty() {
                    let existing = self.pending_signature.get_or_insert_with(String::new);
                    existing.push_str(&chunk.content);
                }
            }
            ChatStreamEvent::ReasoningChunk(chunk) => {
                self.close_text();

                let id = match self.active_reasoning_id.clone() {
                    Some(id) => id,
                    None => {
                        let id = self.alloc_id("reasoning");
                        self.active_reasoning_id = Some(id.clone());
                        self.pending
                            .push_back(Ok(ModelEvent::ReasoningStart { id: id.clone() }));
                        id
                    }
                };

                if !chunk.content.is_empty() {
                    self.pending.push_back(Ok(ModelEvent::ReasoningDelta {
                        id,
                        delta: chunk.content,
                    }));
                }
            }
            ChatStreamEvent::Chunk(chunk) => {
                self.close_reasoning();

                let id = match self.active_text_id.clone() {
                    Some(id) => id,
                    None => {
                        let id = self.alloc_id("text");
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

        if let Some(final_calls) = end.captured_tool_calls() {
            emit_tool_ends(&mut self.open_tools, &mut self.pending, final_calls);
        } else {
            emit_remaining_tool_ends(&mut self.open_tools, &mut self.pending);
        }

        if let Some(usage) = end.captured_usage.as_ref().map(map_usage) {
            self.pending.push_back(Ok(ModelEvent::Usage(usage)));
        }

        let reason = map_stop_reason(end.captured_stop_reason.as_ref());
        self.pending.push_back(Ok(ModelEvent::Finish { reason }));
    }

    fn close_reasoning(&mut self) {
        if let Some(id) = self.active_reasoning_id.take() {
            let signature = self.pending_signature.take();
            self.pending
                .push_back(Ok(ModelEvent::ReasoningEnd { id, signature }));
        } else if let Some(sig) = self.pending_signature.take() {
            let id = self.alloc_id("reasoning");
            self.pending
                .push_back(Ok(ModelEvent::ReasoningStart { id: id.clone() }));
            self.pending.push_back(Ok(ModelEvent::ReasoningEnd {
                id,
                signature: Some(sig),
            }));
        }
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
