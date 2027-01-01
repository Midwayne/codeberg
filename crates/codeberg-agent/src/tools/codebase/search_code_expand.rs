//! Bounded top-hit chunk expansion for `search_code`.

use std::sync::Arc;

use futures::future::join_all;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::hits::{unwrap_result_value, SearchHit};
use super::lexical::query_terms;
use crate::context::safe_cut_utf8;
use crate::tools::codebase_trait::CodeSearchBackend;

const MAX_EXPANDED_HITS: usize = 3;
const MAX_BODY_CHARS_PER_HIT: usize = 2_500;
const MAX_BODY_CHARS_TOTAL: usize = 6_000;

/// Expands up to three best-scoring indexed hits via `get_chunk` within a shared body budget.
pub async fn expand_hits(
    backend: &Arc<dyn CodeSearchBackend>,
    hits: &mut [SearchHit],
    query: &str,
    cancel: &CancellationToken,
) {
    let selected = select_expansion_hits(hits, query);

    if selected.is_empty() {
        return;
    }

    let fetches = selected.iter().map(|&index| {
        let repo = hits[index].repo.clone().unwrap_or_default();
        let id = hits[index].id;
        let backend = Arc::clone(backend);
        let token = cancel.clone();

        async move {
            backend
                .call_tool("get_chunk", json!({ "repo": repo, "id": id }), token)
                .await
                .ok()
                .map(unwrap_result_value)
        }
    });
    let bodies = join_all(fetches).await;

    let mut remaining = MAX_BODY_CHARS_TOTAL;

    for (index, detail) in selected.into_iter().zip(bodies) {
        if remaining == 0 {
            break;
        }

        let Some(detail) = detail else {
            continue;
        };
        let Some(full_body) = detail.get("body").and_then(Value::as_str) else {
            continue;
        };
        let limit = MAX_BODY_CHARS_PER_HIT.min(remaining);
        let cut = safe_cut_utf8(full_body, limit);
        let body = full_body[..cut].to_owned();
        let char_count = body.chars().count();
        let truncated =
            detail.get("truncated").and_then(Value::as_bool) == Some(true) || cut < full_body.len();

        remaining = remaining.saturating_sub(char_count);
        hits[index].body = Some(body);
        hits[index].truncated = Some(truncated);
    }
}

fn select_expansion_hits(hits: &[SearchHit], query: &str) -> Vec<usize> {
    let terms = query_terms(query);
    let mut scored: Vec<(usize, f64)> = hits
        .iter()
        .enumerate()
        .filter(|(_, hit)| hit.id > 0 && hit.repo.as_deref().is_some_and(|r| !r.is_empty()))
        .filter(|(_, hit)| hit.body.is_none())
        .map(|(index, hit)| {
            let path = hit.path.to_lowercase();
            let text = format!("{} {}", hit.symbol, hit.snippet).to_lowercase();
            let overlap = terms.iter().fold(0.0, |acc, term| {
                acc + if path.contains(term) { 0.012 } else { 0.0 }
                    + if text.contains(term) { 0.025 } else { 0.0 }
            });

            (index, hit.score + overlap)
        })
        .collect();

    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    scored
        .into_iter()
        .take(MAX_EXPANDED_HITS)
        .map(|(i, _)| i)
        .collect()
}
