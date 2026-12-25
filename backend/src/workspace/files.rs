//! File reads and directory walks shared by tools, indexing and discovery.

use crate::api::{Result, INVALID, MISSING};
use crate::workspace::Repo;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub(super) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

const SKIP_DIRS: &str = include_str!("../../../configs/walk_skip_dirs.txt");

/// Bulky or generated directory names that indexing and trees never descend.
pub(crate) fn skip_dir(name: &std::ffi::OsStr) -> bool {
    SKIP_DIRS.lines().any(|skipped| name == skipped)
}

/// Which files a walk reports. Each mirrors the tool the legacy daemon used.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Walk {
    /// Indexing: every file outside the skip list, ignore files do not apply.
    Index,
    /// grep: ripgrep defaults, so hidden and git-ignored files are skipped.
    Search,
    /// glob: every file, including hidden, ignored and skip-listed ones.
    Files,
}

pub(crate) fn walk(root: &Path, repos: &[Repo], policy: Walk) -> ignore::Walk {
    let nested = nested_roots(root, repos);
    let search = policy == Walk::Search;

    let mut builder = ignore::WalkBuilder::new(root);
    builder
        .standard_filters(false)
        .hidden(search)
        .ignore(search)
        .git_ignore(search)
        .git_exclude(search)
        .git_global(search)
        .parents(search)
        .require_git(true)
        .sort_by_file_path(Path::cmp)
        .filter_entry(move |entry| {
            let directory = entry.file_type().is_some_and(|kind| kind.is_dir());

            entry.depth() == 0
                || (!entry.path_is_symlink()
                    && !nested.iter().any(|path| path == entry.path())
                    && !(directory && policy == Walk::Index && skip_dir(entry.file_name())))
        });

    if search {
        builder.add_custom_ignore_filename(".rgignore");
    }

    builder.build()
}

/// Other configured roots inside `root`; their files belong to the inner root.
pub(crate) fn nested_roots(root: &Path, repos: &[Repo]) -> Vec<PathBuf> {
    repos
        .iter()
        .filter(|repo| repo.root != root && repo.root.starts_with(root))
        .map(|repo| repo.root.clone())
        .collect()
}

/// Read a file for a text tool. Invalid UTF-8 is replaced rather than refused.
pub(crate) fn read_text(path: &Path, label: &str) -> Result<String> {
    if path.is_dir() {
        return Err(MISSING.with(format!("{label} is a directory (use list_dir)")));
    }

    let size = std::fs::metadata(path)?.len();
    if size > MAX_FILE_BYTES {
        return Err(INVALID.with(format!(
            "file too large: {label} ({size} bytes); use read_file with start_line and end_line"
        )));
    }

    Ok(read(path)?)
}

/// Read at most `MAX_FILE_BYTES`, decoding invalid UTF-8 lossily.
pub(crate) fn read(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;

    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
    }

    Ok(decode(bytes))
}

pub(crate) fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

/// Ripgrep treats a NUL byte near the start as a binary file.
pub(crate) fn binary(prefix: &[u8]) -> bool {
    prefix[..prefix.len().min(8192)].contains(&0)
}
