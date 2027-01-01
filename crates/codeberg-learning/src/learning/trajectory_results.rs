//! Tool input and output parsing helpers used by `trajectory.rs`.

use std::collections::BTreeSet;

use serde_json::Value;

use super::types::RetrievedResult;

pub(super) fn collect_input(
    name: &str,
    input: Option<&Value>,
    queries: &mut BTreeSet<String>,
    files: &mut BTreeSet<String>,
    symbols: &mut BTreeSet<String>,
    last_query: &mut Option<String>,
) {
    let Some(obj) = input.and_then(Value::as_object) else {
        return;
    };

    if is_search_tool(name) {
        if let Some(q) = obj
            .get("query")
            .or_else(|| obj.get("pattern"))
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            queries.insert(q.to_owned());
            *last_query = Some(q.to_owned());
        }
    }

    if let Some(path) = obj
        .get("path")
        .or_else(|| obj.get("file"))
        .and_then(Value::as_str)
    {
        files.insert(path.to_owned());
    }

    let sym = obj
        .get("symbol")
        .or_else(|| {
            name.to_ascii_lowercase()
                .contains("symbol")
                .then(|| obj.get("name"))
                .flatten()
        })
        .and_then(Value::as_str);

    if let Some(symbol) = sym {
        symbols.insert(symbol.to_owned());
    }
}

pub(super) fn collect_results(
    tool: &str,
    output: Option<&Value>,
    search_query: Option<&str>,
    tool_call_id: Option<&str>,
    results: &mut Vec<RetrievedResult>,
    files: &mut BTreeSet<String>,
    symbols: &mut BTreeSet<String>,
) {
    let Some(value) = output else {
        return;
    };

    let items: Vec<&Value> = if let Some(arr) = value.as_array() {
        arr.iter().filter(|v| v.is_object()).collect()
    } else if let Some(obj) = value.as_object() {
        let mut found = None;

        for key in ["results", "hits", "chunks", "matches", "references"] {
            if let Some(arr) = obj.get(key).and_then(Value::as_array) {
                found = Some(arr.iter().filter(|v| v.is_object()).collect());
                break;
            }
        }

        found.unwrap_or_else(|| vec![value])
    } else {
        return;
    };

    for (idx, item) in items.into_iter().enumerate() {
        let path = non_empty_str(item.get("path").or_else(|| item.get("file")));
        let symbol = non_empty_str(item.get("symbol").or_else(|| item.get("name")));

        if path.is_none() && symbol.is_none() {
            continue;
        }

        if let Some(ref p) = path {
            files.insert(p.clone());
        }

        if let Some(ref s) = symbol {
            symbols.insert(s.clone());
        }

        let snippet = non_empty_str(item.get("snippet").or_else(|| item.get("body")))
            .map(|text| text.chars().take(2_000).collect());

        results.push(RetrievedResult {
            tool: tool.to_owned(),
            tool_call_id: tool_call_id.map(str::to_owned),
            rank: idx + 1,
            score: item.get("score").and_then(Value::as_f64),
            repo: non_empty_str(item.get("repo")),
            path,
            symbol,
            start_line: item
                .get("start_line")
                .or_else(|| item.get("startLine"))
                .and_then(Value::as_u64),
            end_line: item
                .get("end_line")
                .or_else(|| item.get("endLine"))
                .and_then(Value::as_u64),
            snippet,
            search_query: search_query.map(str::to_owned),
            opened: None,
        });
    }
}

pub(super) fn is_search_tool(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["search", "grep", "references", "symbol"]
        .iter()
        .any(|needle| lower.contains(needle))
}

fn non_empty_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
