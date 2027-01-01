//! Age-based cleanup candidate scanning for chats, knowledge, and training artifacts.
use super::hub::ProjectContext;
use codeberg_d::local_views::learning::KNOWLEDGE_CATEGORIES;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const CLEANUP_CATEGORIES: [&str; 3] = ["chats", "knowledge", "training"];

pub(crate) struct FileTarget {
    pub path: PathBuf,
    pub size: u64,
}

pub(crate) async fn collect_old_chats(
    ctx: &Arc<ProjectContext>,
    cutoff: i64,
) -> Vec<(String, u64)> {
    let Ok(summaries) = ctx.store.list().await else {
        return Vec::new();
    };

    summaries
        .into_iter()
        .filter(|item| item.updated_at < cutoff)
        .map(|item| {
            let json_path = ctx.sessions_dir.join(format!("{}.json", item.id));
            let size = fs::symlink_metadata(&json_path)
                .ok()
                .filter(|meta| meta.is_file())
                .map(|meta| meta.len())
                .unwrap_or(0);
            (item.id, size)
        })
        .collect()
}

pub(crate) fn scan_learning_files(
    learning_root: &Path,
    category: &str,
    cutoff: i64,
) -> Vec<FileTarget> {
    let (dirs, ext): (Vec<PathBuf>, &str) = match category {
        "knowledge" => (
            KNOWLEDGE_CATEGORIES
                .iter()
                .map(|bucket| learning_root.join("knowledge").join(bucket))
                .collect(),
            ".md",
        ),
        "training" => (
            ["candidates", "training", "eval", "dismissed"]
                .iter()
                .map(|bucket| learning_root.join("datasets").join(bucket))
                .collect(),
            ".json",
        ),
        _ => return Vec::new(),
    };

    let mut targets = Vec::new();
    for dir in dirs {
        let Ok(meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }

        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(ext))
            {
                continue;
            }

            let Ok(info) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !info.is_file() {
                continue;
            }

            let mtime_ms = info
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(i64::MAX);

            if mtime_ms < cutoff {
                targets.push(FileTarget {
                    path,
                    size: info.len(),
                });
            }
        }
    }

    targets
}

pub(crate) fn parse_categories(value: Option<&Value>) -> Option<Vec<String>> {
    let arr = value?.as_array()?;
    if arr.is_empty() {
        return None;
    }

    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let cat = item.as_str()?;
        if !CLEANUP_CATEGORIES.contains(&cat) || !seen.insert(cat) {
            return None;
        }
        out.push(cat.to_owned());
    }

    Some(out)
}
