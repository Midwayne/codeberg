//! Persistent prefix checkpoint cache for request compaction.
//!
//! Matches `agent/src/core/request-budget/checkpoints.ts`: stores only the
//! summary marker and message positions keyed by chained prefix hashes and
//! policy hash, reusing original attachments and system text verbatim.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::estimate::{prefix_hashes, sha256_hex};
use super::types::{BudgetMessage, BudgetPart, BudgetRequest, BudgetRole};
use crate::context::ContextStore;

const CHECKPOINT_VERSION: u8 = 1;
const MAX_RESTORE_PASSES: usize = 32;

static HISTORY_FILE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<history_file>([^<]+)</history_file>").expect("history file regex must compile")
});

/// Saved compaction boundary replacing a prefix of `count` messages with `marker`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestCheckpoint {
    pub count: usize,
    pub marker: BudgetMessage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserve_user: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedCheckpoint {
    version: u8,
    hash: String,
    count: usize,
    marker: BudgetMessage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preserve_user: Option<usize>,
}

/// Disk-backed prefix checkpoint cache scoped to one `ContextStore` and policy hash.
#[derive(Clone)]
pub struct RequestCheckpoints {
    store: Arc<ContextStore>,
    rel_dir: String,
    directory: PathBuf,
}

impl RequestCheckpoints {
    /// Creates a checkpoint store under `<context_root>/checkpoints/request-<hash(policy)>`.
    pub fn new(store: Arc<ContextStore>, policy: &str) -> Self {
        let rel_dir = format!("checkpoints/request-{}", sha256_hex(policy));
        let directory = store.root().join(&rel_dir);

        Self {
            store,
            rel_dir,
            directory,
        }
    }

    /// Reapplies all matching saved prefix checkpoints to `input`.
    pub async fn restore(&self, input: &BudgetRequest) -> BudgetRequest {
        let files = list_checkpoint_files(&self.directory).await;

        if files.is_empty() {
            return input.clone();
        }

        let mut request = input.clone();
        let mut visited: HashSet<String> = HashSet::new();

        for _ in 0..MAX_RESTORE_PASSES {
            let keys = prefix_hashes(&request.prompt);
            let Some(saved) = self.load(&keys, &files).await else {
                break;
            };

            if !visited.insert(saved.hash.clone()) {
                break;
            }

            if saved.count > request.prompt.len() {
                break;
            }

            let prefix = &request.prompt[..saved.count];

            if let Some(keep_idx) = saved.preserve_user {
                if prefix.get(keep_idx).map(|m| m.role) != Some(BudgetRole::User) {
                    break;
                }
            }

            let mut next_prompt: Vec<BudgetMessage> = prefix
                .iter()
                .filter(|msg| msg.role == BudgetRole::System)
                .cloned()
                .collect();

            next_prompt.push(saved.marker);

            if let Some(keep_idx) = saved.preserve_user {
                next_prompt.push(prefix[keep_idx].clone());
            }

            next_prompt.extend_from_slice(&request.prompt[saved.count..]);
            request.prompt = next_prompt;
        }

        request
    }

    /// Persists `checkpoint` keyed by the prefix hash of `request.prompt[..checkpoint.count]`.
    pub async fn save(&self, request: &BudgetRequest, checkpoint: &RequestCheckpoint) {
        if checkpoint.count == 0 {
            return;
        }

        let keys = prefix_hashes(&request.prompt);
        let Some(key) = keys.get(checkpoint.count - 1) else {
            return;
        };

        let record = SavedCheckpoint {
            version: CHECKPOINT_VERSION,
            hash: key.clone(),
            count: checkpoint.count,
            marker: checkpoint.marker.clone(),
            preserve_user: checkpoint.preserve_user,
        };

        let Ok(json) = serde_json::to_string(&record) else {
            return;
        };

        let rel_path = format!("{}/{key}.json", self.rel_dir);

        // Checkpoints are reusable derived data; persistence failure keeps the run usable.
        let _ = self.store.write_rel_atomic(&rel_path, &json).await;
    }

    async fn load(&self, keys: &[String], files: &HashSet<String>) -> Option<SavedCheckpoint> {
        for index in (0..keys.len()).rev() {
            let key = &keys[index];
            let file_name = format!("{key}.json");

            if !files.contains(&file_name) {
                continue;
            }

            let path = self.directory.join(&file_name);
            let Ok(raw) = tokio::fs::read_to_string(&path).await else {
                continue;
            };
            let Ok(saved) = serde_json::from_str::<SavedCheckpoint>(&raw) else {
                continue;
            };

            if !is_valid_checkpoint(&saved, key, index + 1) {
                continue;
            }

            let text = marker_text(&saved.marker);

            if !history_archives_resolve(&text, |file| self.store.resolve(file).is_some()) {
                continue;
            }

            return Some(saved);
        }

        None
    }
}

/// Returns `true` when `text` references at least one `<history_file>` and every one resolves.
pub fn history_archives_resolve<F>(text: &str, resolve: F) -> bool
where
    F: Fn(&str) -> bool,
{
    let mut found = false;

    for caps in HISTORY_FILE_RE.captures_iter(text) {
        let Some(path) = caps.get(1).map(|m| m.as_str().trim()) else {
            return false;
        };

        if path.is_empty() || !resolve(path) {
            return false;
        }

        found = true;
    }

    found
}

async fn list_checkpoint_files(directory: &PathBuf) -> HashSet<String> {
    let Ok(mut entries) = tokio::fs::read_dir(directory).await else {
        return HashSet::new();
    };

    let mut out = HashSet::new();

    while let Ok(Some(entry)) = entries.next_entry().await {
        if let Some(name) = entry.file_name().to_str() {
            out.insert(name.to_owned());
        }
    }

    out
}

fn is_valid_checkpoint(saved: &SavedCheckpoint, key: &str, count: usize) -> bool {
    saved.version == CHECKPOINT_VERSION
        && saved.hash == key
        && saved.count == count
        && saved.marker.role == BudgetRole::User
        && saved
            .marker
            .content
            .iter()
            .all(|part| matches!(part, BudgetPart::Text { .. }))
        && saved.preserve_user.is_none_or(|idx| idx < count)
}

fn marker_text(marker: &BudgetMessage) -> String {
    marker
        .content
        .iter()
        .filter_map(|part| match part {
            BudgetPart::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
