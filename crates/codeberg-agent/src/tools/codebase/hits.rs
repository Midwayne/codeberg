//! Search hit extraction and normalization from daemon tool responses.

use serde_json::Value;

pub use super::hit_types::SearchHit;
use crate::tools::codebase_trait::CodeSearchResult;

/// Unwraps a `CodeSearchResult` into its JSON value.
pub fn unwrap_result_value(result: CodeSearchResult) -> Value {
    match result {
        CodeSearchResult::Value(value) | CodeSearchResult::Spill(value) => value,
    }
}

/// Extracts normalized hits from `hybrid_search` rows or flat search hit arrays.
pub fn extract_hits(value: &Value, fallback_repo: Option<&str>) -> Vec<SearchHit> {
    let Some(rows) = value.as_array() else {
        return Vec::new();
    };

    rows.iter()
        .filter_map(|row| parse_hybrid_or_flat(row, fallback_repo))
        .collect()
}

/// Extracts normalized hits from `grep` match arrays.
pub fn extract_grep_hits(value: &Value, fallback_repo: Option<&str>) -> Vec<SearchHit> {
    let Some(rows) = value.as_array() else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(rows.len());

    for row in rows {
        let Some(obj) = row.as_object() else {
            continue;
        };

        let Some(path) = non_empty_str(obj.get("path")) else {
            continue;
        };

        let line = obj.get("line").and_then(Value::as_u64).unwrap_or(0);

        if line == 0 {
            continue;
        }

        let repo = non_empty_str(obj.get("repo"))
            .or(fallback_repo)
            .map(ToOwned::to_owned);
        let snippet = obj
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        out.push(SearchHit {
            id: 0,
            repo,
            path: path.to_owned(),
            symbol: String::new(),
            start_line: line,
            end_line: line,
            score: 1.0,
            snippet,
            body: None,
            truncated: None,
        });
    }

    out
}

fn parse_hybrid_or_flat(row: &Value, fallback_repo: Option<&str>) -> Option<SearchHit> {
    let obj = row.as_object()?;

    if let Some(inner) = obj.get("hit") {
        let mut hit = normalize_hit(inner, fallback_repo)?;

        if let Some(score) = obj.get("final_score").and_then(Value::as_f64) {
            if score.is_finite() {
                hit.score = score;
            }
        }

        if hit.id == 0 {
            if let Some(context) = obj.get("context").and_then(Value::as_str) {
                hit.body = Some(context.to_owned());
                hit.truncated = obj.get("context_truncated").and_then(Value::as_bool);
            }
        }

        return Some(hit);
    }

    normalize_hit(row, fallback_repo)
}

fn normalize_hit(raw: &Value, fallback_repo: Option<&str>) -> Option<SearchHit> {
    let obj = raw.as_object()?;
    let path = non_empty_str(obj.get("path"))?;
    let (start_line, end_line) = parse_lines(obj);
    let snippet = obj
        .get("snippet")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .or_else(|| {
            obj.get("body")
                .and_then(Value::as_str)
                .map(|body| body.chars().take(400).collect())
        })
        .unwrap_or_default();

    Some(SearchHit {
        id: obj.get("id").and_then(Value::as_u64).unwrap_or(0),
        repo: non_empty_str(obj.get("repo"))
            .or(fallback_repo)
            .map(ToOwned::to_owned),
        path: path.to_owned(),
        symbol: obj
            .get("symbol")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        start_line,
        end_line,
        score: obj.get("score").and_then(Value::as_f64).unwrap_or(1.0),
        snippet,
        body: None,
        truncated: None,
    })
}

fn parse_lines(obj: &serde_json::Map<String, Value>) -> (u64, u64) {
    if let Some(lines) = obj.get("lines").and_then(Value::as_str) {
        if let Some((start, end)) = lines.trim().split_once('-') {
            if let (Ok(s), Ok(e)) = (start.parse::<u64>(), end.parse::<u64>()) {
                return (s, e);
            }
        }

        if let Ok(single) = lines.trim().parse::<u64>() {
            return (single, single);
        }
    }

    let start = obj.get("start_line").and_then(Value::as_u64).unwrap_or(0);
    let end = obj.get("end_line").and_then(Value::as_u64).unwrap_or(start);

    (start, end)
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|s| !s.is_empty())
}
