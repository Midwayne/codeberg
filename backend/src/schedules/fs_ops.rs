//! Shared symlink-safe, bounded, atomic JSON file operations for schedules and background jobs.

use super::ScheduleError;
use crate::platform::{self, Dir};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::Path;

pub const MAX_RECORD_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) fn open_dir_nofollow(path: &Path) -> io::Result<Option<Dir>> {
    match platform::open_dir_nofollow(path) {
        Ok(dir) => Ok(Some(dir)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

pub(crate) fn open_subdir_nofollow(parent: &Dir, name: &str) -> io::Result<Option<Dir>> {
    match platform::open_subdir_nofollow(parent, name) {
        Ok(dir) => Ok(Some(dir)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

pub(crate) fn read_regular_nofollow(parent: &Dir, name: &str) -> io::Result<Option<Vec<u8>>> {
    platform::read_bounded_in(parent, name, MAX_RECORD_BYTES)
}

/// Ensures `sessions_dir` and each relative subdirectory component exist without following symlinks.
pub(crate) fn ensure_nested_dir(sessions_dir: &Path, segments: &[&str]) -> io::Result<Dir> {
    let mut current = platform::ensure_dir_nofollow(sessions_dir)?;

    for segment in segments {
        current = platform::ensure_subdir_nofollow(&current, segment)?;
    }

    Ok(current)
}

/// Acquires an exclusive advisory lock on `sessions_dir` while performing a synchronous filesystem op.
pub(crate) fn with_project_lock<T>(
    sessions_dir: &Path,
    create_if_missing: bool,
    op: impl FnOnce() -> Result<T, ScheduleError>,
) -> Result<T, ScheduleError> {
    if create_if_missing {
        fs::create_dir_all(sessions_dir)?;
    }

    let (_dir, _lock) = match platform::lock_dir(sessions_dir) {
        Ok(pair) => pair,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return op(),
        Err(err) => return Err(err.into()),
    };

    op()
}

/// Atomically writes pretty-printed JSON with `sync_all`, symlink rejection on target, and dir sync.
pub(crate) fn write_json_atomic<T: Serialize + ?Sized>(
    dir_handle: &Dir,
    dir_path: &Path,
    file_name: &str,
    value: &T,
) -> Result<(), ScheduleError> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');

    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(ScheduleError::InvalidData(
            "Record exceeds its 32 MiB size limit.".into(),
        ));
    }

    platform::write_atomic(dir_handle, dir_path, file_name, &bytes)?;

    Ok(())
}
