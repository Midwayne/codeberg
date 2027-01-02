//! Repository-key listing injected into the dynamic system block.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::tools::{CodeSearchBackend, CodeSearchResult};

const MAX_REPOSITORIES_LISTED: usize = 50;

/// Default timeout so a stalled search backend cannot block the first turn.
pub const REPOSITORIES_TIMEOUT: Duration = Duration::from_secs(3);

/// Indexed repository entry surfaced to the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryEntry {
    pub key: String,
    pub root: String,
}

/// Fetches repository keys from `backend` when the `repos` tool is offered.
///
/// Fails open to `None` on timeout, error, or unexpected payload so the agent
/// can still call the `repos` tool directly.
pub async fn repository_context(
    backend: &dyn CodeSearchBackend,
    tool_names: &[&str],
    timeout: Duration,
    cancel: CancellationToken,
) -> Option<String> {
    if !tool_names.contains(&"repos") {
        return None;
    }

    let entries = list_repositories(backend, timeout, cancel).await;

    format_repository_context(&entries)
}

/// Formats repository entries into the dynamic system prompt section.
pub fn format_repository_context(entries: &[RepositoryEntry]) -> Option<String> {
    if entries.is_empty() {
        return None;
    }

    let listed = &entries[..entries.len().min(MAX_REPOSITORIES_LISTED)];
    let mut lines = vec![
        "Repositories:".to_owned(),
        "Pass a key as `repo` to the code tools. This list can be out of date; call repos if a repository seems missing.".to_owned(),
    ];

    for repo in listed {
        lines.push(format!("- {}: {}", repo.key, repo.root));
    }

    if entries.len() > listed.len() {
        lines.push(format!(
            "{} more; call repos for the full list.",
            entries.len() - listed.len()
        ));
    }

    Some(lines.join("\n"))
}

async fn list_repositories(
    backend: &dyn CodeSearchBackend,
    timeout: Duration,
    parent_cancel: CancellationToken,
) -> Vec<RepositoryEntry> {
    let child = parent_cancel.child_token();
    let call = backend.call_tool("repos", json!({}), child.clone());

    let result = tokio::select! {
        biased;
        () = parent_cancel.cancelled() => {
            child.cancel();
            return Vec::new();
        }
        () = tokio::time::sleep(timeout) => {
            child.cancel();
            return Vec::new();
        }
        res = call => res,
    };

    let Ok(search_result) = result else {
        return Vec::new();
    };

    let value = match search_result {
        CodeSearchResult::Value(v) | CodeSearchResult::Spill(v) => v,
    };

    parse_repositories(&value)
}

fn parse_repositories(value: &Value) -> Vec<RepositoryEntry> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|item| {
            let key = item.get("key")?.as_str()?;
            let root = item.get("root")?.as_str()?;

            Some(RepositoryEntry {
                key: key.to_owned(),
                root: root.to_owned(),
            })
        })
        .collect()
}
