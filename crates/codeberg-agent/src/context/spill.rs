//! Bounded large tool-output spilling returning a head/tail preview and file pointer.

use serde_json::Value;

use super::limits::{
    safe_cut_utf8, safe_start_utf8, SPILL_CHARS, SPILL_HEAD_CHARS, SPILL_TAIL_CHARS,
};
use super::store::{ContextError, ContextStore};

const SPILL_PREFIX: &str = "[spilled to ";
const TERMINAL_TOOLS: &[&str] = &["pipe", "shell", "bash", "terminal"];

/// True when `value` already holds a spill preview header.
pub fn is_spill_preview(value: &str) -> bool {
    value.starts_with(SPILL_PREFIX)
}

/// True when `tool_name` belongs to the terminal tool family logged to `terminals/`.
pub fn is_terminal_tool(tool_name: &str) -> bool {
    TERMINAL_TOOLS.contains(&tool_name)
}

/// Extract the top-level array count recorded in a spill preview header, if present.
pub fn spill_result_count(value: &str) -> Option<usize> {
    if !is_spill_preview(value) {
        return None;
    }

    let marker = "; result_count=";
    let rest = value.split_once(marker)?.1;
    let digits = rest.split(';').next()?;

    digits.parse::<usize>().ok()
}

/// Build a head/tail preview referencing `file` as the authoritative copy.
pub fn spill_preview(
    file: &str,
    text: &str,
    head_chars: usize,
    tail_chars: usize,
    result_count: Option<usize>,
) -> String {
    let char_len = text.chars().count();
    let count = result_count.map_or_else(String::new, |n| format!("; result_count={n}"));
    let head_end = safe_cut_utf8(text, head_chars);
    let tail_start = safe_start_utf8(text, char_len.saturating_sub(tail_chars));

    [
        format!("[spilled to {file} — {char_len} chars{count}; the middle is only in that file]"),
        "<head>".to_owned(),
        text[..head_end].to_owned(),
        "</head>".to_owned(),
        "<tail>".to_owned(),
        text[tail_start..].to_owned(),
        "</tail>".to_owned(),
        "Use context_grep or context_read on that file before answering from the omitted middle."
            .to_owned(),
    ]
    .join("\n")
}

/// Write `text` to the context store and return a head/tail preview when it exceeds `limit`.
///
/// Returns `Ok(None)` when `text` fits inline or is already a spill preview.
pub async fn spill_if_large(
    store: &ContextStore,
    tool_name: &str,
    text: &str,
    limit: Option<usize>,
    result_count: Option<usize>,
) -> Result<Option<String>, ContextError> {
    let threshold = limit.unwrap_or(SPILL_CHARS);

    if text.chars().count() <= threshold || is_spill_preview(text) {
        return Ok(None);
    }

    let path = store.write_tool_output(tool_name, text).await?;
    let preview = spill_preview(
        &path.to_string_lossy(),
        text,
        SPILL_HEAD_CHARS,
        SPILL_TAIL_CHARS,
        result_count,
    );

    Ok(Some(preview))
}

/// Append terminal tool output to `.context/terminals/<tool>.log` when applicable.
pub async fn record_terminal(
    store: &ContextStore,
    tool_name: &str,
    args: &Value,
    text: &str,
) -> Result<(), ContextError> {
    if !is_terminal_tool(tool_name) {
        return Ok(());
    }

    let args_text = value_to_pretty_text(args);
    store.append_terminal(tool_name, &args_text, text).await?;

    Ok(())
}

/// Present a freshly executed tool output to the model, spilling large outputs to disk.
pub async fn present_tool_output(
    store: &ContextStore,
    tool_name: &str,
    args: &Value,
    output: Value,
    limit: Option<usize>,
) -> Result<Value, ContextError> {
    if output.as_str().is_some_and(is_spill_preview) {
        return Ok(output);
    }

    let threshold = limit.unwrap_or(SPILL_CHARS);
    let rendered = value_to_pretty_text(&output);

    if is_terminal_tool(tool_name) {
        record_terminal(store, tool_name, args, &rendered).await?;
    }

    let compact_len = match &output {
        Value::String(text) => text.chars().count(),
        Value::Null => 0,
        other => serde_json::to_string(other)
            .map_or_else(|_| rendered.chars().count(), |s| s.chars().count()),
    };

    if compact_len <= threshold {
        return Ok(output);
    }

    let result_count = output.as_array().map(Vec::len);

    match spill_if_large(store, tool_name, &rendered, Some(threshold), result_count).await? {
        Some(preview) => Ok(Value::String(preview)),
        None => Ok(output),
    }
}

fn value_to_pretty_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}
