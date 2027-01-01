//! Chunk expansion, synthetic usage accounting, and cancellable delays for `DemoProvider`.

use std::collections::VecDeque;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::demo_script::DemoTurn;
use crate::error::LlmError;
use crate::types::{ContentBlock, ModelEvent, TokenUsage};

const CHUNK_CHARS: usize = 12;

/// Expands a planned `DemoTurn` into timed `(event, pause_after)` stream items.
pub(crate) fn expand_turn(
    turn: DemoTurn,
    delta_delay: Duration,
) -> VecDeque<(Result<ModelEvent, LlmError>, Duration)> {
    let mut out = VecDeque::new();

    match turn {
        DemoTurn::Error(message) => {
            out.push_back((
                Err(LlmError::Provider {
                    code: None,
                    message,
                }),
                Duration::ZERO,
            ));
        }
        DemoTurn::Content {
            blocks,
            finish,
            think_beats,
        } => {
            let think_pause =
                Duration::from_millis((delta_delay.as_millis() as u64).saturating_mul(think_beats));
            let usage = usage_of(&blocks);

            for (index, block) in blocks.into_iter().enumerate() {
                expand_block(&mut out, index, block, delta_delay, think_pause);
            }

            out.push_back((Ok(ModelEvent::Usage(usage)), Duration::ZERO));
            out.push_back((Ok(ModelEvent::Finish { reason: finish }), Duration::ZERO));
        }
    }

    out
}

fn expand_block(
    out: &mut VecDeque<(Result<ModelEvent, LlmError>, Duration)>,
    index: usize,
    block: ContentBlock,
    delta_delay: Duration,
    think_pause: Duration,
) {
    let id = format!("demo-{index}");

    match block {
        ContentBlock::Reasoning { text, signature } => {
            out.push_back((
                Ok(ModelEvent::ReasoningStart { id: id.clone() }),
                think_pause,
            ));

            for chunk in chunk_chars(&text) {
                out.push_back((
                    Ok(ModelEvent::ReasoningDelta {
                        id: id.clone(),
                        delta: chunk,
                    }),
                    delta_delay,
                ));
            }

            out.push_back((
                Ok(ModelEvent::ReasoningEnd { id, signature }),
                Duration::ZERO,
            ));
        }
        ContentBlock::Text { text } => {
            let open_pause = if index == 0 {
                think_pause
            } else {
                Duration::ZERO
            };
            out.push_back((Ok(ModelEvent::TextStart { id: id.clone() }), open_pause));

            for chunk in chunk_chars(&text) {
                out.push_back((
                    Ok(ModelEvent::TextDelta {
                        id: id.clone(),
                        delta: chunk,
                    }),
                    delta_delay,
                ));
            }

            out.push_back((Ok(ModelEvent::TextEnd { id }), Duration::ZERO));
        }
        ContentBlock::ToolCall {
            id: call_id,
            name,
            arguments,
            thought_signatures,
        } => {
            let serialized = arguments.to_string();
            out.push_back((
                Ok(ModelEvent::ToolCallStart {
                    id: call_id.clone(),
                    name: name.clone(),
                }),
                Duration::ZERO,
            ));
            out.push_back((
                Ok(ModelEvent::ToolCallDelta {
                    id: call_id.clone(),
                    delta: serialized,
                }),
                Duration::ZERO,
            ));
            out.push_back((
                Ok(ModelEvent::ToolCallEnd {
                    id: call_id,
                    name,
                    arguments,
                    thought_signatures,
                }),
                Duration::ZERO,
            ));
        }
        ContentBlock::RedactedReasoning { data } => {
            out.push_back((
                Ok(ModelEvent::RedactedReasoning { data, index: None }),
                Duration::ZERO,
            ));
        }
        ContentBlock::Image { .. } | ContentBlock::ToolResult { .. } => {}
    }
}

fn chunk_chars(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();

    chars
        .chunks(CHUNK_CHARS)
        .map(|slice| slice.iter().collect())
        .collect()
}

/// Computes rough four-characters-per-token synthetic usage for demo turns.
pub(crate) fn usage_of(blocks: &[ContentBlock]) -> TokenUsage {
    let chars: usize = blocks
        .iter()
        .map(|block| match block {
            ContentBlock::Text { text } | ContentBlock::Reasoning { text, .. } => {
                text.chars().count()
            }
            _ => 0,
        })
        .sum();

    TokenUsage {
        input_tokens: 1_200,
        output_tokens: chars.div_ceil(4) as u64,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        reasoning_tokens: 0,
    }
}

/// Sleeps for `duration`, returning `false` immediately if `cancel` fires.
pub(crate) async fn sleep_or_cancel(duration: Duration, cancel: &CancellationToken) -> bool {
    tokio::select! {
        biased;
        () = cancel.cancelled() => false,
        () = tokio::time::sleep(duration) => true,
    }
}
