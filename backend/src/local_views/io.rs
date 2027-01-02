use super::{LocalViewError, LocalViewResult};
use crate::platform::{self, Dir};
use serde::de::DeserializeOwned;
use std::fs::File;
use std::io;
use std::path::Path;

/// Default maximum JSON document size for settings and metadata files (1 MiB).
pub const DEFAULT_JSON_LIMIT: u64 = 1024 * 1024;

/// Maximum canvas scene size matching the browser canvas route (20 MB).
pub const CANVAS_JSON_LIMIT: u64 = 20_000_000;

/// Maximum SKILL.md document size matching skill preview/import (256 KiB).
pub const SKILL_FILE_LIMIT: u64 = 256 * 1024;

/// Reject path separators, traversal segments, empty names, and NUL bytes.
pub fn validate_safe_segment(name: &str) -> bool {
    platform::is_safe_segment(name)
}

/// Match Node's `isValidSessionId`: 1..=64 ASCII alphanumerics, `_`, or `-`.
pub fn is_valid_session_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Open an existing directory without following a symlink at the final component.
pub fn open_dir_nofollow(path: &Path) -> io::Result<Dir> {
    platform::open_dir_nofollow(path)
}

/// Open a direct child directory under `parent` without following symlinks.
pub fn open_sub_dir_nofollow(parent: &Dir, name: &str) -> io::Result<Dir> {
    platform::open_subdir_nofollow(parent, name)
}

/// Open a regular file under `parent` without following symlinks.
pub fn open_regular_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    platform::open_regular_nofollow(parent, name)
}

/// Read a regular file up to `max_bytes`, rejecting symlinks, non-files, and oversized files.
pub fn read_bounded_file(path: &Path, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    platform::read_bounded_nofollow(path, max_bytes)
}

/// Read a regular child file relative to an open directory handle without following symlinks.
pub fn read_bounded_in(dir: &Dir, name: &str, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    platform::read_bounded_in(dir, name, max_bytes)
}

/// Bounded symlink-safe JSON file reader returning `Ok(None)` when absent.
pub fn read_json_bounded<T: DeserializeOwned>(
    path: &Path,
    max_bytes: u64,
) -> LocalViewResult<Option<T>> {
    let bytes = read_bounded_file(path, max_bytes)
        .map_err(|error| LocalViewError::unavailable(format!("Cannot read file: {error}")))?;

    let Some(bytes) = bytes else {
        return Ok(None);
    };

    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| LocalViewError::unavailable(format!("Invalid JSON: {error}")))
}

/// Directory-relative bounded symlink-safe JSON reader returning `Ok(None)` when absent.
pub fn read_json_in<T: DeserializeOwned>(
    dir: &Dir,
    name: &str,
    max_bytes: u64,
) -> LocalViewResult<Option<T>> {
    let bytes = read_bounded_in(dir, name, max_bytes)
        .map_err(|error| LocalViewError::unavailable(format!("Cannot read file: {error}")))?;

    let Some(bytes) = bytes else {
        return Ok(None);
    };

    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| LocalViewError::unavailable(format!("Invalid JSON: {error}")))
}
