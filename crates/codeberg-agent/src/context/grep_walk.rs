//! Bounded directory walker and regex group-depth check for `context_grep`.

use std::fs;
use std::path::{Path, PathBuf};

use super::limits::{MAX_GREP_FILES, MAX_REGEX_GROUP_DEPTH, MAX_WALK_DEPTH};
use super::store::ContextStore;

const SKIP_DIRS: &[&str] = &["node_modules", ".git"];

/// Reject regex patterns whose nested group depth exceeds `MAX_REGEX_GROUP_DEPTH`.
pub fn exceeds_regex_group_depth(pattern: &str) -> bool {
    let mut depth = 0usize;
    let mut in_class = false;
    let mut chars = pattern.chars();

    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let _ = chars.next();
        } else if in_class {
            in_class = ch != ']';
        } else if ch == '[' {
            in_class = true;
        } else if ch == '(' {
            depth += 1;

            if depth > MAX_REGEX_GROUP_DEPTH {
                return true;
            }
        } else if ch == ')' && depth > 0 {
            depth -= 1;
        }
    }

    false
}

/// Collect readable files under `requested`, honoring allowed roots and walk bounds.
///
/// Returns `None` when `requested` cannot be resolved or is neither a file nor directory,
/// and `Some(vec![])` for an allowed empty directory.
pub(super) fn collect_files(store: &ContextStore, requested: &str) -> Option<Vec<PathBuf>> {
    let real = store.resolve(requested)?;
    let meta = fs::metadata(&real).ok()?;

    if meta.is_file() {
        return Some(vec![real]);
    }

    if !meta.is_dir() {
        return None;
    }

    let mut out = Vec::new();
    walk_files(store, &real, 0, &mut out);

    Some(out)
}

fn walk_files(store: &ContextStore, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_WALK_DEPTH || out.len() >= MAX_GREP_FILES {
        return;
    }

    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    let mut entries: Vec<_> = read_dir.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        if out.len() >= MAX_GREP_FILES {
            return;
        }

        let name = entry.file_name().to_string_lossy().into_owned();

        if SKIP_DIRS.contains(&name.as_str()) {
            continue;
        }

        let Ok(file_type) = entry.file_type() else {
            continue;
        };

        if file_type.is_symlink() {
            continue;
        }

        let Some(child) = store.resolve(&entry.path().to_string_lossy()) else {
            continue;
        };

        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };

        if super::safe_io::is_symlink_or_reparse(&meta) {
            continue;
        }

        if meta.is_dir() {
            walk_files(store, &child, depth + 1, out);
        } else if meta.is_file() {
            out.push(child);
        }
    }
}
