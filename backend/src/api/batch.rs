//! Cheap, read-only queries sharing one immutable index publication.
use super::{string, Backend, Result, INTERNAL, INVALID};
use axum::{extract::State, Json};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) const LOOKUPS: &[&str] = &["get_chunk", "file_outline", "find_symbol", "search_graph"];

pub(super) async fn batch(
    State(backend): State<Arc<Backend>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let calls = body["calls"]
        .as_array()
        .filter(|calls| (1..=8).contains(&calls.len()))
        .ok_or_else(|| INVALID.with("provide one to eight lookup calls"))?
        .clone();

    tokio::task::spawn_blocking(move || {
        let snapshot = backend.index.snapshot();
        let mut results: Vec<Value> = Vec::with_capacity(calls.len());

        for (i, call) in calls.iter().enumerate() {
            if let Some(previous) = calls[..i].iter().position(|item| item == call) {
                results.push(results[previous].clone());
                continue;
            }

            let result = if LOOKUPS.contains(&string(call, "name")) {
                backend.run(call, Some(&snapshot), None)
            } else {
                Err(INVALID.with("use /tools/call for tools outside the batch catalogue"))
            };

            results.push(match result {
                Ok(value) => json!({"result":value}),
                Err(err) => err.batch_error(),
            });
        }
        Json(json!({"results":results}))
    })
    .await
    .map_err(|_| INTERNAL)
}
