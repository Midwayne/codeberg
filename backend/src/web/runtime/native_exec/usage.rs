//! Usage metric formatting and symlink-safe append-only monthly ledger recording.

use codeberg_d::platform::{ensure_dir_nofollow, open_file_append_nofollow};
use codeberg_llm::TokenUsage;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use time::OffsetDateTime;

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

pub(crate) fn record_usage(usage_dir: &Path, metric: Value, failed: &Arc<AtomicU64>) {
    let dir = usage_dir.to_path_buf();
    let counter = Arc::clone(failed);

    tokio::task::spawn_blocking(move || {
        if append_usage_line(&dir, &metric).is_err() {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });
}

fn append_usage_line(dir: &Path, metric: &Value) -> std::io::Result<()> {
    let dir_handle = ensure_dir_nofollow(dir)?;

    let ts = metric
        .get("timestamp")
        .and_then(Value::as_i64)
        .unwrap_or_else(codeberg_d::schedules::now_unix_ms);
    let secs = ts.div_euclid(1000);
    let dt =
        OffsetDateTime::from_unix_timestamp(secs).unwrap_or_else(|_| OffsetDateTime::now_utc());
    let name = format!("{:04}-{:02}.jsonl", dt.year(), u8::from(dt.month()));

    let mut file = open_file_append_nofollow(&dir_handle, &name)?;
    let mut line = serde_json::to_vec(metric).map_err(std::io::Error::other)?;
    line.push(b'\n');
    file.write_all(&line)?;

    Ok(())
}
