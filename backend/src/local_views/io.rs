use super::{LocalViewError, LocalViewResult};
use rustix::fs::{openat, Mode, OFlags};
use serde::de::DeserializeOwned;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Default maximum JSON document size for settings and metadata files (1 MiB).
pub const DEFAULT_JSON_LIMIT: u64 = 1024 * 1024;

/// Maximum canvas scene size matching the browser canvas route (20 MB).
pub const CANVAS_JSON_LIMIT: u64 = 20_000_000;

/// Maximum SKILL.md document size matching skill preview/import (256 KiB).
pub const SKILL_FILE_LIMIT: u64 = 256 * 1024;

const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

/// Reject path separators, traversal segments, empty names, and NUL bytes.
pub fn validate_safe_segment(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

/// Match Node's `isValidSessionId`: 1..=64 ASCII alphanumerics, `_`, or `-`.
pub fn is_valid_session_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Open an existing directory without following a symlink at the final component.
pub fn open_dir_nofollow(path: &Path) -> io::Result<File> {
    Ok(File::from(rustix::fs::open(
        path,
        READ_FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?))
}

/// Open a direct child directory under `parent` without following symlinks.
pub fn open_sub_dir_nofollow(parent: &File, name: &str) -> io::Result<File> {
    if !validate_safe_segment(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid directory segment",
        ));
    }

    Ok(File::from(openat(
        parent,
        name,
        READ_FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?))
}

/// Open a regular file under `parent` without following symlinks.
pub fn open_regular_nofollow(parent: &File, name: &str) -> io::Result<File> {
    if !validate_safe_segment(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid filename segment",
        ));
    }

    let file = File::from(openat(parent, name, READ_FLAGS, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }

    Ok(file)
}

/// Read a regular file up to `max_bytes`, rejecting symlinks, non-files, and oversized files.
pub fn read_bounded_file(path: &Path, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    read_bounded_handle(file, max_bytes).map(Some)
}

/// Read a regular child file relative to an open directory handle with `O_NOFOLLOW`.
pub fn read_bounded_in(dir: &File, name: &str, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match open_regular_nofollow(dir, name) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    read_bounded_handle(file, max_bytes).map(Some)
}

fn read_bounded_handle(file: File, max_bytes: u64) -> io::Result<Vec<u8>> {
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }

    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;

    if bytes.len() as u64 > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds size limit",
        ));
    }

    Ok(bytes)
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
    dir: &File,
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
