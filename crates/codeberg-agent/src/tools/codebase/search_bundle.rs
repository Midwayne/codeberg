//! Bounded cross-repository `search_bundle` tool matching `agent/src/core/tools/search-bundle.ts`.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::future::join_all;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::hits::{extract_hits, unwrap_result_value, SearchHit};
use super::lexical::{run_lexical_fallback, LexicalQuery};
use super::search_bundle_output::{
    bound_bundle, interleave_hits, truncate_chars, BundleError, MAX_BUNDLE_HITS, MAX_ERROR_CHARS,
};
use super::search_bundle_plan::{search_bundle_spec, validate_plan, BundleQuery};
use super::search_code::{SearchHitSink, SearchMode};
use super::timeout::{cancelled_outcome, run_with_timeout};
use crate::tools::codebase_trait::CodeSearchBackend;
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

/// Experimental read-only parallel fan-out across up to four explicit repo/query pairs.
pub struct SearchBundleTool {
    backend: Arc<dyn CodeSearchBackend>,
    mode: SearchMode,
    has_find_symbol: bool,
    has_get_chunk: bool,
    timeout: Option<Duration>,
    on_results: Option<SearchHitSink>,
}

impl SearchBundleTool {
    /// Creates a `search_bundle` executor backed by `backend`.
    pub fn new(
        backend: Arc<dyn CodeSearchBackend>,
        has_hybrid: bool,
        has_find_symbol: bool,
        has_get_chunk: bool,
        timeout: Option<Duration>,
        on_results: Option<SearchHitSink>,
    ) -> Self {
        let mode = if has_hybrid {
            SearchMode::Hybrid
        } else {
            SearchMode::Lexical
        };

        Self {
            backend,
            mode,
            has_find_symbol,
            has_get_chunk,
            timeout,
            on_results,
        }
    }

    /// Overrides the retrieval strategy (`Hybrid`, `Dense`, or `Lexical`).
    pub fn with_mode(mut self, mode: SearchMode) -> Self {
        self.mode = mode;
        self
    }

    async fn run_one_search(
        &self,
        item: BundleQuery,
        cancel: CancellationToken,
    ) -> (Vec<SearchHit>, Option<BundleError>) {
        let fetched = match self.mode {
            SearchMode::Hybrid | SearchMode::Dense => {
                let tool_name = match self.mode {
                    SearchMode::Hybrid => "hybrid_search",
                    SearchMode::Dense => "search",
                    SearchMode::Lexical => unreachable!(),
                };
                let args = json!({ "repo": item.repo, "query": item.query, "k": MAX_BUNDLE_HITS });

                self.backend
                    .call_tool(tool_name, args, cancel)
                    .await
                    .map(|result| {
                        let value = unwrap_result_value(result);
                        let mut hits = extract_hits(&value, Some(&item.repo));
                        hits.truncate(MAX_BUNDLE_HITS);
                        hits.retain(|hit| {
                            hit.repo
                                .as_deref()
                                .is_none_or(|repo| repo == item.repo.as_str())
                        });

                        for hit in &mut hits {
                            hit.repo = Some(item.repo.clone());
                        }

                        hits
                    })
            }
            SearchMode::Lexical => {
                run_lexical_fallback(
                    &self.backend,
                    LexicalQuery {
                        query: &item.query,
                        repo: Some(&item.repo),
                        path_glob: None,
                        kind: None,
                        k: MAX_BUNDLE_HITS,
                        has_find_symbol: self.has_find_symbol,
                    },
                    cancel,
                )
                .await
            }
        };

        match fetched {
            Ok(hits) => (hits, None),
            Err(err) => (
                Vec::new(),
                Some(BundleError {
                    repo: item.repo,
                    stage: "search",
                    error: truncate_chars(&err.to_string(), MAX_ERROR_CHARS),
                }),
            ),
        }
    }

    async fn expand_one(
        &self,
        mut hit: SearchHit,
        cancel: CancellationToken,
    ) -> (SearchHit, Option<BundleError>) {
        if hit.id == 0 || !self.has_get_chunk {
            return (hit, None);
        }

        let repo = hit.repo.clone().unwrap_or_default();
        let args = json!({ "repo": repo, "id": hit.id });

        match self.backend.call_tool("get_chunk", args, cancel).await {
            Ok(result) => {
                let detail = unwrap_result_value(result);

                if let Some(body) = detail.get("body").and_then(Value::as_str) {
                    hit.body = Some(body.to_owned());
                    hit.truncated =
                        Some(detail.get("truncated").and_then(Value::as_bool) == Some(true));
                }

                (hit, None)
            }
            Err(err) => (
                hit,
                Some(BundleError {
                    repo,
                    stage: "chunk",
                    error: truncate_chars(&err.to_string(), MAX_ERROR_CHARS),
                }),
            ),
        }
    }
}

#[async_trait]
impl ToolExecutor for SearchBundleTool {
    fn spec(&self) -> ToolSpec {
        search_bundle_spec()
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let queries = match validate_plan(&args) {
            Ok(plan) => plan,
            Err(msg) => return ToolOutcome::error("invalid_args", msg),
        };

        run_with_timeout(
            "search_bundle",
            self.timeout,
            &ctx.cancel,
            |cancel| async move {
                let search_outputs = join_all(
                    queries
                        .into_iter()
                        .map(|item| self.run_one_search(item, cancel.clone())),
                )
                .await;

                if cancel.is_cancelled() {
                    return cancelled_outcome("search_bundle");
                }

                let mut groups = Vec::with_capacity(search_outputs.len());
                let mut errors = Vec::new();

                for (hits, err) in search_outputs {
                    groups.push(hits);

                    if let Some(error) = err {
                        errors.push(error);
                    }
                }

                let mut ranked = interleave_hits(groups);
                let omitted = ranked.len().saturating_sub(MAX_BUNDLE_HITS);
                ranked.truncate(MAX_BUNDLE_HITS);

                let expanded_outputs = join_all(
                    ranked
                        .into_iter()
                        .map(|hit| self.expand_one(hit, cancel.clone())),
                )
                .await;

                if cancel.is_cancelled() {
                    return cancelled_outcome("search_bundle");
                }

                let mut expanded = Vec::with_capacity(expanded_outputs.len());

                for (hit, err) in expanded_outputs {
                    expanded.push(hit);

                    if let Some(error) = err {
                        errors.push(error);
                    }
                }

                let bundle = bound_bundle(expanded, errors, omitted);

                if let Some(sink) = &self.on_results {
                    sink(&bundle.evidence);
                }

                match serde_json::to_value(bundle) {
                    Ok(value) => ToolOutcome::ok(value),
                    Err(err) => ToolOutcome::error("serialize_error", err.to_string()),
                }
            },
        )
        .await
    }
}
