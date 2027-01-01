//! Safe, symlink-rejecting, atomic JSON and JSONL storage helpers shared across Knowledge and Learning.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

use serde::de::DeserializeOwned;
use serde::Serialize;
use tempfile::NamedTempFile;

use crate::error::LearningError;

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Rejects symlinks (and Windows reparse points) when `path` already exists on disk.
pub fn reject_symlink_if_exists(path: &Path) -> Result<(), LearningError> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };

    if is_symlink_or_reparse(&meta) {
        return Err(LearningError::InvalidInput(
            "symlinks are not allowed inside the learning directory".into(),
        ));
    }

    Ok(())
}

/// Resolves `rel` beneath `root`, rejecting absolute paths, `..` traversal, and symlinks.
pub fn resolve_contained_path(root: &Path, rel: &Path) -> Result<PathBuf, LearningError> {
    if rel.is_absolute() {
        return Err(LearningError::InvalidInput(
            "storage path must be relative".into(),
        ));
    }

    reject_symlink_if_exists(root)?;

    let mut current = root.to_path_buf();

    for component in rel.components() {
        match component {
            Component::Normal(part) => current.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(LearningError::InvalidInput(
                    "storage path escapes project learning directory".into(),
                ));
            }
        }

        reject_symlink_if_exists(&current)?;
    }

    Ok(current)
}

/// Ensures `root` and every directory component leading to `target` exist without symlinks.
pub fn ensure_parent_dir(root: &Path, target: &Path) -> Result<PathBuf, LearningError> {
    let parent = target
        .parent()
        .ok_or_else(|| LearningError::InvalidInput("missing parent directory".into()))?;

    let rel_parent = parent
        .strip_prefix(root)
        .map_err(|_| LearningError::InvalidInput("path escapes learning root".into()))?;

    reject_symlink_if_exists(root)?;

    let mut current = root.to_path_buf();
    fs::create_dir_all(&current).map_err(|err| LearningError::Storage(err.to_string()))?;
    reject_symlink_if_exists(&current)?;

    for component in rel_parent.components() {
        if let Component::Normal(part) = component {
            current.push(part);

            if fs::symlink_metadata(&current).is_ok() {
                reject_symlink_if_exists(&current)?;
            } else {
                match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        reject_symlink_if_exists(&current)?;
                    }
                    Err(err) => return Err(LearningError::Storage(err.to_string())),
                }
            }
        }
    }

    Ok(current)
}

/// Atomically writes a pretty JSON value beneath `root/rel`.
pub fn write_json_atomic<T: Serialize>(
    root: &Path,
    rel: &Path,
    value: &T,
) -> Result<(), LearningError> {
    let target = resolve_contained_path(root, rel)?;
    let parent = ensure_parent_dir(root, &target)?;
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|err| LearningError::Storage(err.to_string()))?;

    let mut temp =
        NamedTempFile::new_in(&parent).map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.write_all(&bytes)
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.write_all(b"\n")
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.as_file()
        .sync_all()
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.persist(&target)
        .map_err(|err| LearningError::Storage(err.error.to_string()))?;

    Ok(())
}

/// Reads raw bytes from `root/rel` with `O_NOFOLLOW`, returning `Ok(None)` when absent.
pub fn read_bytes_optional(root: &Path, rel: &Path) -> Result<Option<Vec<u8>>, LearningError> {
    let target = resolve_contained_path(root, rel)?;

    let mut file = match open_nofollow(&target, false) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    Ok(Some(bytes))
}

/// Reads and deserializes JSON from `root/rel`, returning `Ok(None)` when absent.
pub fn read_json_optional<T: DeserializeOwned>(
    root: &Path,
    rel: &Path,
) -> Result<Option<T>, LearningError> {
    let Some(bytes) = read_bytes_optional(root, rel)? else {
        return Ok(None);
    };

    let parsed =
        serde_json::from_slice(&bytes).map_err(|err| LearningError::Storage(err.to_string()))?;

    Ok(Some(parsed))
}

/// Appends one serialized JSON line to `root/rel`, creating parent directories as needed.
pub fn append_jsonl_line<T: Serialize>(
    root: &Path,
    rel: &Path,
    value: &T,
) -> Result<(), LearningError> {
    let target = resolve_contained_path(root, rel)?;
    ensure_parent_dir(root, &target)?;

    let mut line =
        serde_json::to_vec(value).map_err(|err| LearningError::Storage(err.to_string()))?;
    line.push(b'\n');

    let mut file =
        open_nofollow(&target, true).map_err(|err| LearningError::Storage(err.to_string()))?;

    file.write_all(&line)
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    file.sync_data()
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    Ok(())
}

/// Reads all valid non-empty JSON lines from `root/rel`, skipping malformed or truncated lines.
pub fn read_jsonl_lines<T: DeserializeOwned>(
    root: &Path,
    rel: &Path,
) -> Result<Vec<T>, LearningError> {
    let target = resolve_contained_path(root, rel)?;

    let file = match open_nofollow(&target, false) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    let reader = BufReader::new(file);
    let mut items = Vec::new();

    for (line_idx, line) in reader.lines().enumerate() {
        let line = line.map_err(|err| LearningError::Storage(err.to_string()))?;
        let trimmed = line.trim();

        if trimmed.is_empty() {
            continue;
        }

        match serde_json::from_str::<T>(trimmed) {
            Ok(item) => items.push(item),
            Err(err) => {
                eprintln!(
                    "codeberg-learning: skipping malformed JSONL line {} in {}: {err}",
                    line_idx + 1,
                    target.display()
                );
            }
        }
    }

    Ok(items)
}

fn open_nofollow(path: &Path, append: bool) -> std::io::Result<File> {
    let mut opts = OpenOptions::new();

    if append {
        opts.create(true).append(true);
    } else {
        opts.read(true);
    }

    #[cfg(unix)]
    opts.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);

    opts.open(path)
}

#[cfg(windows)]
fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(windows))]
fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}
