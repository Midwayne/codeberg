//! Cross-platform symlink-safe directory, file, atomic write, and locking wrappers.

use super::{imp, is_safe_segment, Dir, DirLock, EntryMeta};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// Creates `path` and missing parents using mode `0700` on Unix.
pub fn create_dir_private(path: &Path) -> io::Result<()> {
    imp::create_dir_private(path)
}

/// Applies private (`0700`) permissions to an existing directory on Unix.
pub fn set_dir_private_mode(path: &Path) -> io::Result<()> {
    imp::set_dir_private_mode(path)
}

/// Exclusively creates a new file using mode `0600` on Unix.
pub fn create_private_file(path: &Path) -> io::Result<File> {
    imp::create_private_file(path)
}

/// Opens a configured root directory, allowing the root itself to be a symlink
/// (for example macOS `/var` -> `/private/var`), while keeping child lookups strict.
pub fn open_root_dir(path: &Path) -> io::Result<Dir> {
    imp::open_root_dir(path).map(Dir)
}

/// Opens an existing directory without following a symlink at the final component.
pub fn open_dir_nofollow(path: &Path) -> io::Result<Dir> {
    imp::open_dir_nofollow(path).map(Dir)
}

/// Validates `path` is not a symlink, creates it privately if absent, and opens it.
pub fn ensure_dir_nofollow(path: &Path) -> io::Result<Dir> {
    imp::ensure_dir_nofollow(path).map(Dir)
}

/// Opens a direct child directory under `parent` without following symlinks.
pub fn open_subdir_nofollow(parent: &Dir, name: &str) -> io::Result<Dir> {
    require_segment(name)?;
    imp::open_subdir_nofollow(&parent.0, name).map(Dir)
}

/// Creates a direct child directory under `parent` if absent, then opens it without following symlinks.
pub fn ensure_subdir_nofollow(parent: &Dir, name: &str) -> io::Result<Dir> {
    require_segment(name)?;
    imp::ensure_subdir_nofollow(&parent.0, name).map(Dir)
}

/// Opens a regular file at `path` without following symlinks.
pub fn open_file_nofollow(path: &Path) -> io::Result<File> {
    let file = imp::open_file_nofollow(path)?;
    ensure_regular(file)
}

/// Opens a regular direct child file under `parent` without following symlinks.
pub fn open_regular_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    require_segment(name)?;
    let file = imp::open_regular_nofollow(&parent.0, name)?;
    ensure_regular(file)
}

/// Opens or creates a private regular file under `parent` for appending without following symlinks.
pub fn open_file_append_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    require_segment(name)?;
    let file = imp::open_file_append_nofollow(&parent.0, name)?;
    ensure_regular(file)
}

/// Opens an existing regular file under `parent` read/write without following symlinks.
pub fn open_file_rw_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    require_segment(name)?;
    let file = imp::open_file_rw_nofollow(&parent.0, name)?;
    ensure_regular(file)
}

/// Reads a regular file up to `max_bytes`, returning `Ok(None)` if absent.
pub fn read_bounded_nofollow(path: &Path, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match open_file_nofollow(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    read_bounded_handle(file, max_bytes).map(Some)
}

/// Reads a regular child file under `parent` up to `max_bytes`, returning `Ok(None)` if absent.
pub fn read_bounded_in(parent: &Dir, name: &str, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match open_regular_nofollow(parent, name) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    read_bounded_handle(file, max_bytes).map(Some)
}

/// Inspects a direct child entry under `parent` without following symlinks.
pub fn entry_meta_nofollow(parent: &Dir, name: &str) -> io::Result<Option<EntryMeta>> {
    require_segment(name)?;
    imp::entry_meta_nofollow(&parent.0, name)
}

/// Computes an optimistic-concurrency version token from an open file handle.
pub fn file_version(file: &File) -> io::Result<String> {
    let meta = file.metadata()?;
    Ok(metadata_version(&meta))
}

/// Computes an optimistic-concurrency version token from file metadata.
pub fn metadata_version(meta: &fs::Metadata) -> String {
    imp::metadata_version(meta)
}

/// Rejects symlinks and unlinks a direct child entry under `parent`.
pub fn unlink_nofollow(parent: &Dir, name: &str) -> io::Result<Option<EntryMeta>> {
    require_segment(name)?;
    imp::unlink_nofollow(&parent.0, name)
}

/// Atomically writes `bytes` to `dir_path/filename` with symlink rejection and `0600` on Unix.
pub fn write_atomic(
    dir: &Dir,
    dir_path: &Path,
    filename: &str,
    bytes: &[u8],
) -> io::Result<String> {
    require_segment(filename)?;
    imp::write_atomic(&dir.0, dir_path, filename, bytes)
}

/// Ensures the parent directory exists without following symlinks and atomically writes `path`.
pub fn write_atomic_path(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent directory"))?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid target filename"))?;

    let dir = ensure_dir_nofollow(parent)?;
    write_atomic(&dir, parent, name, bytes)?;

    Ok(())
}

/// Opens `path` without following symlinks and acquires a non-blocking exclusive advisory lock.
pub fn try_lock_dir(path: &Path) -> io::Result<(Dir, DirLock)> {
    let (dir, lock) = imp::try_lock_dir(path)?;
    Ok((Dir(dir), DirLock(lock)))
}

/// Opens `path` without following symlinks and acquires a blocking exclusive advisory lock.
pub fn lock_dir(path: &Path) -> io::Result<(Dir, DirLock)> {
    let (dir, lock) = imp::lock_dir(path)?;
    Ok((Dir(dir), DirLock(lock)))
}

fn require_segment(name: &str) -> io::Result<()> {
    if !is_safe_segment(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid path segment",
        ));
    }

    Ok(())
}

fn ensure_regular(file: File) -> io::Result<File> {
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }

    Ok(file)
}

fn read_bounded_handle(file: File, max_bytes: u64) -> io::Result<Vec<u8>> {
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
