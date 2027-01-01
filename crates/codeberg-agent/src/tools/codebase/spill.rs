//! Context-store spilling adapter for codebase tool outputs.

use serde_json::Value;

use crate::context::{present_tool_output, spill_preview, SPILL_HEAD_CHARS, SPILL_TAIL_CHARS};
use crate::tools::codebase_trait::CodeSearchResult;
use crate::tools::core::{ToolCallContext, ToolOutcome};

/// Presents a `CodeSearchResult`, spilling oversized payloads into `ctx.context_store`.
pub async fn present_result(
    tool_name: &str,
    args: &Value,
    result: CodeSearchResult,
    ctx: &ToolCallContext,
    spill_enabled: bool,
    limit: Option<usize>,
) -> ToolOutcome {
    match result {
        CodeSearchResult::Spill(payload) => ToolOutcome::ok(format_backend_spill(payload)),
        CodeSearchResult::Value(value) => {
            present_value(tool_name, args, value, ctx, spill_enabled, limit).await
        }
    }
}

/// Spills `value` into `ctx.context_store` when enabled and oversized.
pub async fn present_value(
    tool_name: &str,
    args: &Value,
    value: Value,
    ctx: &ToolCallContext,
    spill_enabled: bool,
    limit: Option<usize>,
) -> ToolOutcome {
    if !spill_enabled {
        return ToolOutcome::ok(value);
    }

    let Some(store) = ctx.context_store.as_deref() else {
        return ToolOutcome::ok(value);
    };

    match present_tool_output(store, tool_name, args, value, limit).await {
        Ok(presented) => ToolOutcome::ok(presented),
        Err(err) => ToolOutcome::error(err.code(), err.to_string()),
    }
}

fn format_backend_spill(payload: Value) -> Value {
    if let Some(text) = payload.as_str() {
        return Value::String(text.to_owned());
    }

    let Some(obj) = payload.as_object() else {
        return payload;
    };

    if obj.contains_key("preview") {
        return payload;
    }

    let head = obj.get("head").and_then(Value::as_str).unwrap_or_default();
    let tail = obj.get("tail").and_then(Value::as_str).unwrap_or_default();
    let digest = obj
        .get("digest")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let count = obj.get("count").and_then(Value::as_u64).map(|n| n as usize);

    if head.is_empty() && tail.is_empty() {
        return payload;
    }

    let combined = format!("{head}\n{tail}");
    let preview = spill_preview(
        &format!("backend-transfer:{digest}"),
        &combined,
        SPILL_HEAD_CHARS,
        SPILL_TAIL_CHARS,
        count,
    );

    let mut out = obj.clone();
    out.insert("preview".to_owned(), Value::String(preview));

    Value::Object(out)
}
