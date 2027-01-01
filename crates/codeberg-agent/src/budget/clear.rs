//! Clearing older large tool results to context-store file pointers.

use super::plan::{clear_plan, ClearOptions};
use super::types::{BudgetMessage, BudgetPart, BudgetRequest, BudgetRole, BudgetToolOutput};
use crate::context::{is_spill_preview, ContextError, ContextStore};

/// Share of ceiling where older turns' large tool results begin clearing.
pub const CLEAR_TRIGGER: f64 = 0.5;

/// Share of ceiling where current-turn older tool results also clear.
pub const CURRENT_TURN_TRIGGER: f64 = 0.75;

/// Share of ceiling where a near-compaction notice is emitted.
pub const SUMMARY_SOON: f64 = 0.9;

/// Tool results shorter than this cost less than the pointer that replaces them.
pub const MIN_CLEAR_CHARS: usize = 1_000;

/// Prefix marking a cleared tool-result pointer.
pub const CLEARED_PREFIX: &str = "[cleared ";

/// True when `text` begins with the cleared-result pointer marker.
pub fn is_cleared_text(text: &str) -> bool {
    text.starts_with(CLEARED_PREFIX)
}

/// Replace clearable large tool results with pointers backed by `store`.
///
/// Already-spilled results reuse their existing file path without rewriting.
pub async fn clear_old_tool_results(
    request: &BudgetRequest,
    store: &ContextStore,
    options: &ClearOptions,
) -> Result<BudgetRequest, ContextError> {
    let clears = clear_plan(&request.prompt, options);

    if !clears.iter().any(|flag| *flag) {
        return Ok(request.clone());
    }

    let mut clear_index = 0usize;
    let mut prompt = Vec::with_capacity(request.prompt.len());

    for message in &request.prompt {
        if message.role != BudgetRole::Tool {
            prompt.push(message.clone());
            continue;
        }

        let mut content = Vec::with_capacity(message.content.len());

        for part in &message.content {
            match part {
                BudgetPart::ToolResult {
                    tool_call_id,
                    tool_name,
                    output,
                } => {
                    let should_clear = clears.get(clear_index).copied().unwrap_or(false);
                    clear_index += 1;

                    let next_output = if should_clear {
                        cleared_output(tool_name, output, store).await?
                    } else {
                        output.clone()
                    };

                    content.push(BudgetPart::ToolResult {
                        tool_call_id: tool_call_id.clone(),
                        tool_name: tool_name.clone(),
                        output: next_output,
                    });
                }
                other => content.push(other.clone()),
            }
        }

        prompt.push(BudgetMessage {
            role: message.role,
            content,
            provider_options: message.provider_options.clone(),
        });
    }

    let mut next = request.clone();
    next.prompt = prompt;

    Ok(next)
}

/// Extract plain text or compact JSON from eligible tool outputs; leave errors/content alone.
pub fn output_text(output: &BudgetToolOutput) -> Option<String> {
    match output {
        BudgetToolOutput::Text { value } => Some(value.clone()),
        BudgetToolOutput::Json { value } => serde_json::to_string(value).ok(),
        BudgetToolOutput::ErrorText { .. }
        | BudgetToolOutput::ErrorJson { .. }
        | BudgetToolOutput::ExecutionDenied { .. }
        | BudgetToolOutput::Content { .. } => None,
    }
}

async fn cleared_output(
    tool_name: &str,
    output: &BudgetToolOutput,
    store: &ContextStore,
) -> Result<BudgetToolOutput, ContextError> {
    let Some(text) = output_text(output) else {
        return Ok(output.clone());
    };

    let char_len = text.chars().count();

    if char_len < MIN_CLEAR_CHARS || is_cleared_text(&text) {
        return Ok(output.clone());
    }

    let file = match extract_spilled_path(&text) {
        Some(existing) => existing.to_owned(),
        None => store
            .write_tool_output(tool_name, &text)
            .await?
            .to_string_lossy()
            .into_owned(),
    };

    Ok(BudgetToolOutput::Text {
        value: format!(
            "{CLEARED_PREFIX}{tool_name} result: {char_len} chars, saved in {file}. Read it with context_read or context_grep if you need it again.]"
        ),
    })
}

fn extract_spilled_path(text: &str) -> Option<&str> {
    if !is_spill_preview(text) {
        return None;
    }

    let rest = text.strip_prefix("[spilled to ")?;
    let path = rest.split_once(" — ")?.0;

    (!path.is_empty()).then_some(path)
}
