//! Read-only `repo_map` orientation tool combining repository roots, trees, and architecture hubs.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::future::join_all;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::hits::unwrap_result_value;
use super::timeout::run_with_timeout;
use crate::tools::codebase_trait::CodeSearchBackend;
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

const MAX_REPOS_MAPPED: usize = 4;
const DEFAULT_MAX_DEPTH: u64 = 2;
const DEFAULT_HUB_LIMIT: u64 = 10;

/// Summarizes configured repositories, directory trees, and optional graph architecture.
pub struct RepoMapTool {
    backend: Arc<dyn CodeSearchBackend>,
    has_tree: bool,
    has_architecture: bool,
    timeout: Option<Duration>,
}

impl RepoMapTool {
    /// Creates a `repo_map` executor backed by `backend`.
    pub fn new(
        backend: Arc<dyn CodeSearchBackend>,
        has_tree: bool,
        has_architecture: bool,
        timeout: Option<Duration>,
    ) -> Self {
        Self {
            backend,
            has_tree,
            has_architecture,
            timeout,
        }
    }

    async fn resolve_repos(
        &self,
        requested: Option<&str>,
        cancel: CancellationToken,
    ) -> Result<(Vec<Value>, usize), (String, String)> {
        if let Some(repo) = requested {
            return Ok((vec![json!({ "key": repo })], 0));
        }

        let result = self
            .backend
            .call_tool("repos", json!({}), cancel)
            .await
            .map_err(|err| (err.code, err.message))?;
        let value = unwrap_result_value(result);
        let Some(all) = value.as_array() else {
            return Ok((Vec::new(), 0));
        };

        let omitted = all.len().saturating_sub(MAX_REPOS_MAPPED);
        let selected = all.iter().take(MAX_REPOS_MAPPED).cloned().collect();

        Ok((selected, omitted))
    }

    async fn map_one(
        &self,
        repo_entry: Value,
        max_depth: u64,
        hub_limit: u64,
        cancel: CancellationToken,
    ) -> (Value, Vec<Value>) {
        let key = repo_entry
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let mut entry = json!({ "repo": key });
        let mut errors = Vec::new();

        if self.has_tree && !key.is_empty() {
            let args = json!({ "repo": key, "max_depth": max_depth });

            match self.backend.call_tool("tree", args, cancel.clone()).await {
                Ok(result) => entry["tree"] = unwrap_result_value(result),
                Err(err) => errors.push(json!({
                    "repo": key,
                    "stage": "tree",
                    "error": format!("{}: {}", err.code, err.message),
                })),
            }
        }

        if self.has_architecture && !key.is_empty() {
            let args = json!({ "repo": key, "hub_limit": hub_limit });

            match self
                .backend
                .call_tool("get_architecture", args, cancel)
                .await
            {
                Ok(result) => entry["architecture"] = unwrap_result_value(result),
                Err(err) => errors.push(json!({
                    "repo": key,
                    "stage": "architecture",
                    "error": format!("{}: {}", err.code, err.message),
                })),
            }
        }

        (entry, errors)
    }
}

#[async_trait]
impl ToolExecutor for RepoMapTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "repo_map".to_owned(),
            description: concat!(
                "Orient in one or more indexed repositories by combining directory trees ",
                "with optional architecture summaries and call hubs."
            )
            .to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "repo": { "type": "string", "description": "optional repo key to map" },
                    "max_depth": { "type": "integer", "description": "tree depth (1-4, default 2)" },
                    "hub_limit": { "type": "integer", "description": "max architecture hubs (default 10)" }
                }
            }),
            read_only: true,
            title: Some("Repository map".to_owned()),
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let requested = args
            .get("repo")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let max_depth = args
            .get("max_depth")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_MAX_DEPTH)
            .clamp(1, 4);
        let hub_limit = args
            .get("hub_limit")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_HUB_LIMIT)
            .clamp(1, 50);

        run_with_timeout("repo_map", self.timeout, &ctx.cancel, |cancel| async move {
            let (repos, omitted) = match self
                .resolve_repos(requested.as_deref(), cancel.clone())
                .await
            {
                Ok(resolved) => resolved,
                Err((code, message)) => return ToolOutcome::error(code, message),
            };

            let mapped = join_all(
                repos
                    .into_iter()
                    .map(|repo| self.map_one(repo, max_depth, hub_limit, cancel.clone())),
            )
            .await;

            let mut repositories = Vec::with_capacity(mapped.len());
            let mut errors = Vec::new();

            for (entry, entry_errors) in mapped {
                repositories.push(entry);
                errors.extend(entry_errors);
            }

            ToolOutcome::ok(json!({
                "repos": repositories,
                "omitted": omitted,
                "errors": errors,
            }))
        })
        .await
    }
}
