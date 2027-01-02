//! Thought-signature and `redacted_thinking` tracking helpers for `genai_stream`.

use std::collections::VecDeque;

use genai::adapter::AdapterKind;
use genai::chat::{ContentPart, MessageContent};

use crate::error::LlmError;
use crate::types::ModelEvent;

#[derive(Default)]
pub(crate) struct ThoughtTracker {
    pending_anthropic_sig: Option<String>,
    saw_reasoning_text: bool,
    saw_post_reasoning_sig: bool,
    pending_signatures: VecDeque<String>,
    pub emitted_signatures: Vec<String>,
}

impl ThoughtTracker {
    pub(crate) fn on_signature_chunk(&mut self, adapter_kind: AdapterKind, content: String) {
        if content.is_empty() {
            return;
        }

        if adapter_kind == AdapterKind::Anthropic {
            let sig = self.pending_anthropic_sig.get_or_insert_with(String::new);
            sig.push_str(&content);

            if self.saw_reasoning_text {
                self.saw_post_reasoning_sig = true;
            }
        } else {
            self.pending_signatures.push_back(content);
        }
    }

    pub(crate) fn should_split_reasoning(&self, adapter_kind: AdapterKind) -> bool {
        adapter_kind == AdapterKind::Anthropic && self.saw_post_reasoning_sig
    }

    pub(crate) fn note_reasoning_text(&mut self) {
        self.saw_reasoning_text = true;
    }

    pub(crate) fn take_for_reasoning_end(&mut self, adapter_kind: AdapterKind) -> Option<String> {
        let signature = if adapter_kind == AdapterKind::Anthropic {
            self.pending_anthropic_sig.take()
        } else {
            self.pending_signatures.pop_front()
        };

        self.saw_reasoning_text = false;
        self.saw_post_reasoning_sig = false;

        if let Some(sig) = &signature {
            self.record_signature(sig);
        }

        signature
    }

    pub(crate) fn emit_captured_parts(
        &mut self,
        captured: Option<&MessageContent>,
        pending: &mut VecDeque<Result<ModelEvent, LlmError>>,
        alloc_id: &mut impl FnMut(&str) -> String,
    ) {
        let Some(content) = captured else {
            return;
        };

        let mut thought_index = 0usize;

        for part in content.parts() {
            match part {
                ContentPart::ThoughtSignature(sig) => {
                    self.emit_standalone_signature(sig, pending, alloc_id);
                    thought_index += 1;
                }
                ContentPart::Custom(custom)
                    if custom.data.get("type").and_then(|v| v.as_str())
                        == Some("redacted_thinking") =>
                {
                    if let Some(data) = custom.data.get("data").and_then(|v| v.as_str()) {
                        pending.push_back(Ok(ModelEvent::RedactedReasoning {
                            data: data.to_owned(),
                            index: Some(thought_index),
                        }));
                        thought_index += 1;
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn flush_pending(
        &mut self,
        pending: &mut VecDeque<Result<ModelEvent, LlmError>>,
        alloc_id: &mut impl FnMut(&str) -> String,
    ) {
        if let Some(sig) = self.pending_anthropic_sig.take() {
            self.emit_standalone_signature(&sig, pending, alloc_id);
        }

        while let Some(sig) = self.pending_signatures.pop_front() {
            self.emit_standalone_signature(&sig, pending, alloc_id);
        }
    }

    fn emit_standalone_signature(
        &mut self,
        sig: &str,
        pending: &mut VecDeque<Result<ModelEvent, LlmError>>,
        alloc_id: &mut impl FnMut(&str) -> String,
    ) {
        if sig.is_empty() || self.emitted_signatures.iter().any(|seen| seen == sig) {
            return;
        }

        self.record_signature(sig);

        let id = alloc_id("reasoning");
        pending.push_back(Ok(ModelEvent::ReasoningStart { id: id.clone() }));
        pending.push_back(Ok(ModelEvent::ReasoningEnd {
            id,
            signature: Some(sig.to_owned()),
        }));
    }

    fn record_signature(&mut self, sig: &str) {
        if !sig.is_empty() && !self.emitted_signatures.iter().any(|seen| seen == sig) {
            self.emitted_signatures.push(sig.to_owned());
        }
    }
}
