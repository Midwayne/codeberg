//! History bounding and summarization matching `agent/src/core/agent/summary.ts`.

use codeberg_llm::{ContentBlock, LlmProvider, Message, ModelRequest, ModelTarget, SystemBlock};
use tokio_util::sync::CancellationToken;

use crate::agent::error::AgentLoopError;
use crate::budget::{budget_window, estimate_tokens, history_budget, ModelProfile};
use crate::prompts::HISTORY_SUMMARY_SYSTEM;

/// Maximum transcript characters sent to the summarization model.
pub const SUMMARY_INPUT_CHARS: usize = 80_000;

const SUMMARY_MAX_OUTPUT: usize = 2_000;
const SUMMARY_TAIL_CAP: usize = 24_000;
const SHRINK_FACTORS: &[f64] = &[1.0, 0.7, 0.5, 0.35];

/// Bounds a long transcript by keeping head and tail around an omission marker.
pub fn bound_transcript(full: &str, max_chars: usize) -> String {
    let total = full.chars().count();

    if total <= max_chars {
        return full.to_owned();
    }

    let note = "\n\n[middle omitted; the history file has the full transcript]\n\n";
    let note_len = note.chars().count();

    if max_chars <= note_len {
        return full.chars().take(max_chars).collect();
    }

    let available = max_chars - note_len;
    let tail_chars = (available / 3).min(SUMMARY_TAIL_CAP);
    let head_chars = available - tail_chars;

    let head: String = full.chars().take(head_chars).collect();
    let tail: String = full
        .chars()
        .skip(total.saturating_sub(tail_chars))
        .collect();

    format!("{head}{note}{tail}")
        .chars()
        .take(max_chars)
        .collect()
}

/// Summarizes an archived transcript within `summary_profile`'s context window.
///
/// Retries with progressively smaller head/tail slices when the provider reports
/// a context-window overflow.
pub async fn summarize_within_window(
    provider: &dyn LlmProvider,
    target: &ModelTarget,
    chat_profile: &ModelProfile,
    summary_profile: &ModelProfile,
    transcript: &str,
    output_limit: Option<usize>,
    cancel: &CancellationToken,
) -> Result<String, AgentLoopError> {
    let requested_limit = output_limit.unwrap_or(SUMMARY_MAX_OUTPUT);
    let window = budget_window(summary_profile);
    let max_output = requested_limit
        .min(SUMMARY_MAX_OUTPUT)
        .min((history_budget(chat_profile) as f64 * 0.25).floor() as usize)
        .min((window as f64 * 0.15).floor() as usize)
        .max(1);

    let input_tokens = ((window as f64 * 0.85).floor() as usize)
        .saturating_sub(max_output)
        .saturating_sub(estimate_tokens(HISTORY_SUMMARY_SYSTEM))
        .saturating_sub(32);

    if input_tokens == 0 {
        return Err(AgentLoopError::IncompleteSummary);
    }

    let base_cap = SUMMARY_INPUT_CHARS.min(input_tokens.saturating_mul(4));

    for (attempt, factor) in SHRINK_FACTORS.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(AgentLoopError::Cancelled);
        }

        let char_cap = ((base_cap as f64) * factor).floor() as usize;
        let prompt = bound_transcript(transcript, char_cap);

        let request = ModelRequest {
            target: target.clone(),
            system: vec![SystemBlock::new(HISTORY_SUMMARY_SYSTEM)],
            messages: vec![Message::user_text(prompt)],
            tools: Vec::new(),
            reasoning_effort: None,
            max_tokens: Some(max_output as u32),
            temperature: None,
            response_format: None,
            cache_control: None,
            prompt_cache_key: None,
        };

        match provider.generate(request, cancel.clone()).await {
            Ok(response) => {
                let text = extract_text(&response.content);

                if text.trim().is_empty() {
                    return Err(AgentLoopError::IncompleteSummary);
                }

                return Ok(text);
            }
            Err(err) => {
                let wrapped = AgentLoopError::Llm(err);

                if cancel.is_cancelled() {
                    return Err(AgentLoopError::Cancelled);
                }

                if !wrapped.is_context_overflow() || attempt + 1 >= SHRINK_FACTORS.len() {
                    return Err(wrapped);
                }
            }
        }
    }

    Err(AgentLoopError::IncompleteSummary)
}

fn extract_text(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("")
}
