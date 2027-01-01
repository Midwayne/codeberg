//! Usage metric formatting matching `backend/src/usage/summary.rs`.

use codeberg_llm::TokenUsage;
use serde_json::{json, Value};

/// Builds a monthly ledger row compatible with `GET /api/settings/usage` and CSV export.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_usage_metric(
    kind: &str,
    project_id: Option<&str>,
    chat_id: Option<&str>,
    run_id: Option<&str>,
    model_key: &str,
    model_spec: &str,
    usage: &TokenUsage,
    cost_usd: Option<f64>,
) -> Value {
    let mut row = json!({
        "timestamp": codeberg_d::schedules::now_unix_ms(),
        "kind": kind,
        "key": model_key,
        "model": model_spec,
        "inputTokens": usage.input_tokens,
        "outputTokens": usage.output_tokens,
        "cacheReadTokens": usage.cache_read_tokens,
        "cacheWriteTokens": usage.cache_write_tokens,
    });

    if let Some(obj) = row.as_object_mut() {
        if let Some(project) = project_id.filter(|id| !id.is_empty()) {
            obj.insert("project".to_owned(), Value::String(project.to_owned()));
        }

        if let Some(chat) = chat_id.filter(|id| !id.is_empty()) {
            obj.insert("chatId".to_owned(), Value::String(chat.to_owned()));
        }

        if let Some(run) = run_id.filter(|id| !id.is_empty()) {
            obj.insert("runId".to_owned(), Value::String(run.to_owned()));
        }

        if let Some(cost) = cost_usd.filter(|value| value.is_finite()) {
            obj.insert("costUsd".to_owned(), json!(cost));
        }
    }

    row
}
