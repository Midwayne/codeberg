//! JSONL protocol types, strict response validation, and usage sink trait.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::BrowserError;
use crate::context::safe_cut_utf8;

const MAX_RAW_RESULT_CHARS: usize = 40_000;
const MAX_RETURNED_RESULT_CHARS: usize = 20_000;
const MAX_URLS: usize = 50;

/// Completion status emitted by the Browser Use Python worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserTaskStatus {
    Completed,
    Incomplete,
    Error,
}

/// Optional options controlling session reuse and retention on `browser_task`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTaskOptions {
    pub session_id: Option<String>,
    pub keep_open: Option<bool>,
}

/// Token counts reported by one Browser Use run (`input_tokens` includes cache reads).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

/// Async sink recording Browser Use spend under `provider:model`.
#[async_trait]
pub trait BrowserUsageSink: Send + Sync {
    async fn record(&self, model: &str, usage: BrowserUsage);
}

/// Parsed single-line response from the Browser Use worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerResult {
    pub status: BrowserTaskStatus,
    pub result: String,
    pub urls: Option<Vec<String>>,
    pub keep_open: bool,
    pub usage: Option<BrowserUsage>,
}

/// Tool output returned by `BrowserSupervisor::run_task`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTaskOutput {
    pub status: BrowserTaskStatus,
    pub result: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub urls: Option<Vec<String>>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_open: Option<bool>,
}

/// Strictly validates and parses one JSONL line returned by the Python browser worker.
pub fn parse_worker_result(line: &str) -> Result<WorkerResult, BrowserError> {
    let value: Value =
        serde_json::from_str(line).map_err(|err| BrowserError::InvalidResponse(err.to_string()))?;
    let Some(obj) = value.as_object() else {
        return Err(BrowserError::InvalidResponse(
            "expected JSON object".to_string(),
        ));
    };

    let status = match obj.get("status").and_then(Value::as_str) {
        Some("completed") => BrowserTaskStatus::Completed,
        Some("incomplete") => BrowserTaskStatus::Incomplete,
        Some("error") => BrowserTaskStatus::Error,
        _ => {
            return Err(BrowserError::InvalidResponse(
                "missing or invalid status".to_string(),
            ))
        }
    };

    let Some(raw_result) = obj.get("result").and_then(Value::as_str) else {
        return Err(BrowserError::InvalidResponse(
            "missing string result".to_string(),
        ));
    };

    if raw_result.chars().count() > MAX_RAW_RESULT_CHARS {
        return Err(BrowserError::InvalidResponse(
            "result exceeds 40000 characters".to_string(),
        ));
    }

    let Some(keep_open) = obj.get("keepOpen").and_then(Value::as_bool) else {
        return Err(BrowserError::InvalidResponse(
            "missing boolean keepOpen".to_string(),
        ));
    };

    let urls = parse_urls(obj.get("urls"))?;
    let usage = parse_usage(obj.get("usage"))?;

    let cut = safe_cut_utf8(raw_result, MAX_RETURNED_RESULT_CHARS);

    Ok(WorkerResult {
        status,
        result: raw_result[..cut].to_string(),
        urls,
        keep_open,
        usage,
    })
}

fn parse_urls(field: Option<&Value>) -> Result<Option<Vec<String>>, BrowserError> {
    let Some(raw) = field else {
        return Ok(None);
    };

    let Some(arr) = raw.as_array() else {
        return Err(BrowserError::InvalidResponse(
            "urls must be an array".to_string(),
        ));
    };

    if arr.len() > MAX_URLS {
        return Err(BrowserError::InvalidResponse(
            "urls exceeds 50 entries".to_string(),
        ));
    }

    let mut urls = Vec::with_capacity(arr.len());

    for item in arr {
        let Some(text) = item.as_str() else {
            return Err(BrowserError::InvalidResponse(
                "urls must contain strings".to_string(),
            ));
        };
        urls.push(text.to_string());
    }

    Ok(Some(urls))
}

fn parse_usage(field: Option<&Value>) -> Result<Option<BrowserUsage>, BrowserError> {
    let Some(raw) = field else {
        return Ok(None);
    };

    let Some(obj) = raw.as_object() else {
        return Err(BrowserError::InvalidResponse(
            "usage must be an object".to_string(),
        ));
    };

    let get = |name: &str| {
        obj.get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| BrowserError::InvalidResponse(format!("invalid usage.{name}")))
    };

    Ok(Some(BrowserUsage {
        input_tokens: get("inputTokens")?,
        output_tokens: get("outputTokens")?,
        cache_read_tokens: get("cacheReadTokens")?,
        cache_write_tokens: get("cacheWriteTokens")?,
    }))
}
