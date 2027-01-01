//! Unified `search_code` tool wrapping `hybrid_search`, `search`, or lexical fallback.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::hits::{extract_hits, unwrap_result_value, SearchHit};
use super::lexical::{run_lexical_fallback, LexicalQuery};
use super::search_code_expand::expand_hits;
use super::timeout::{cancelled_outcome, run_with_timeout};
use crate::tools::codebase_trait::{CodeSearchBackend, CodeSearchError};
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

/// Callback invoked with the full hits discovered by `search_code` or `search_bundle`.
pub type SearchHitSink = Arc<dyn Fn(&[SearchHit]) + Send + Sync>;

/// Retrieval strategy selected from the backend's advertised tool catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Hybrid,
    Dense,
    Lexical,
}

/// Built-in semantic + lexical code search tool.
pub struct SearchCodeTool {
    backend: Arc<dyn CodeSearchBackend>,
    mode: SearchMode,
    has_find_symbol: bool,
    has_get_chunk: bool,
    default_k: usize,
    timeout: Option<Duration>,
    on_results: Option<SearchHitSink>,
}

impl SearchCodeTool {
    /// Creates a `search_code` executor for `backend` using `mode`.
    pub fn new(
        backend: Arc<dyn CodeSearchBackend>,
        mode: SearchMode,
        has_find_symbol: bool,
        has_get_chunk: bool,
        default_k: usize,
        timeout: Option<Duration>,
        on_results: Option<SearchHitSink>,
    ) -> Self {
        Self {
            backend,
            mode,
            has_find_symbol,
            has_get_chunk,
            default_k: default_k.max(1),
            timeout,
            on_results,
        }
    }

    async fn fetch_hits(
        &self,
        args: &Value,
        query: &str,
        k: usize,
        cancel: CancellationToken,
    ) -> Result<Vec<SearchHit>, CodeSearchError> {
        let repo = non_empty(args, "repo");
        let path_glob = non_empty(args, "path_glob");
        let kind = non_empty(args, "kind");

        match self.mode {
            SearchMode::Hybrid | SearchMode::Dense => {
                let tool_name = match self.mode {
                    SearchMode::Hybrid => "hybrid_search",
                    SearchMode::Dense => "search",
                    SearchMode::Lexical => unreachable!(),
                };
                let mut call_args = json!({ "query": query, "k": k });

                for key in ["repo", "path_glob", "kind", "min_score"] {
                    if let Some(val) = args.get(key).filter(|v| !v.is_null()) {
                        call_args[key] = val.clone();
                    }
                }

                let result = self.backend.call_tool(tool_name, call_args, cancel).await?;
                let value = unwrap_result_value(result);

                Ok(extract_hits(&value, repo))
            }
            SearchMode::Lexical => {
                run_lexical_fallback(
                    &self.backend,
                    LexicalQuery {
                        query,
                        repo,
                        path_glob,
                        kind,
                        k,
                        has_find_symbol: self.has_find_symbol,
                    },
                    cancel,
                )
                .await
            }
        }
    }
}

#[async_trait]
impl ToolExecutor for SearchCodeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "search_code".to_owned(),
            description: concat!(
                "Search indexed code with hybrid, semantic, or lexical fallback. ",
                "Returns compact chunks with path, lines, snippet, and bounded bodies for top hits."
            )
            .to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "query": { "type": "string" },
                    "k": { "type": "integer", "description": "max results (default 8)" },
                    "repo": { "type": "string", "description": "restrict to one repo key" },
                    "path_glob": { "type": "string", "description": "rg-style glob on chunk paths" },
                    "kind": { "type": "string", "description": "chunk kind filter" },
                    "min_score": { "type": "number", "description": "minimum similarity score (0-1)" }
                },
                "required": ["query"]
            }),
            read_only: true,
            title: Some("Search code".to_owned()),
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let Some(query) = non_empty(&args, "query").map(ToOwned::to_owned) else {
            return ToolOutcome::error("invalid_args", "query must be a non-empty string.");
        };
        let k = args
            .get("k")
            .and_then(Value::as_u64)
            .filter(|&v| v > 0)
            .map_or(self.default_k, |v| (v as usize).min(64));

        run_with_timeout(
            "search_code",
            self.timeout,
            &ctx.cancel,
            |cancel| async move {
                let mut hits = match self.fetch_hits(&args, &query, k, cancel.clone()).await {
                    Ok(found) => found,
                    Err(err) => return ToolOutcome::error(err.code, err.message),
                };

                if cancel.is_cancelled() {
                    return cancelled_outcome("search_code");
                }

                if let Some(sink) = &self.on_results {
                    sink(&hits);
                }

                if self.has_get_chunk {
                    expand_hits(&self.backend, &mut hits, &query, &cancel).await;
                }

                if cancel.is_cancelled() {
                    return cancelled_outcome("search_code");
                }

                ToolOutcome::ok(Value::Array(
                    hits.iter().map(SearchHit::to_compact_json).collect(),
                ))
            },
        )
        .await
    }
}

fn non_empty<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
