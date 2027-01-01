//! Safe, symlink-rejecting, atomic JSON and JSONL storage helpers shared across Knowledge and Learning.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;
use tempfile::NamedTempFile;

use crate::error::LearningError;

/// Resolves `rel` beneath `root`, rejecting absolute paths, `..` traversal, and symlinks.
pub fn resolve_contained_path(root: &Path, rel: &Path) -> Result<PathBuf, LearningError> {
    if rel.is_absolute() {
        return Err(LearningError::InvalidInput(
            "storage path must be relative".into(),
        ));
    }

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

        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() {
                return Err(LearningError::InvalidInput(
                    "symlinks are not allowed inside the learning directory".into(),
                ));
            }
        }
    }

    Ok(current)
}

/// Ensures `root` and every directory component leading to `target` exist without symlinks.
fn ensure_parent_dir(root: &Path, target: &Path) -> Result<PathBuf, LearningError> {
    let parent = target
        .parent()
        .ok_or_else(|| LearningError::InvalidInput("missing parent directory".into()))?;

    let rel_parent = parent
        .strip_prefix(root)
        .map_err(|_| LearningError::InvalidInput("path escapes learning root".into()))?;

    let mut current = root.to_path_buf();
    fs::create_dir_all(&current).map_err(|err| LearningError::Storage(err.to_string()))?;

    for component in rel_parent.components() {
        if let Component::Normal(part) = component {
            current.push(part);

            if let Ok(meta) = fs::symlink_metadata(&current) {
                if meta.file_type().is_symlink() {
                    return Err(LearningError::InvalidInput(
                        "symlinks are not allowed inside the learning directory".into(),
                    ));
                }
            } else {
                fs::create_dir(&current).map_err(|err| LearningError::Storage(err.to_string()))?;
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

/// Reads and deserializes JSON from `root/rel`, returning `Ok(None)` when absent.
pub fn read_json_optional<T: DeserializeOwned>(
    root: &Path,
    rel: &Path,
) -> Result<Option<T>, LearningError> {
    let target = resolve_contained_path(root, rel)?;

    let bytes = match fs::read(&target) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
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

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target)
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    file.write_all(&line)
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    file.sync_data()
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    Ok(())
}

/// Reads all valid non-empty JSON lines from `root/rel`, returning an empty list when absent.
pub fn read_jsonl_lines<T: DeserializeOwned>(
    root: &Path,
    rel: &Path,
) -> Result<Vec<T>, LearningError> {
    let target = resolve_contained_path(root, rel)?;

    let file = match File::open(&target) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    let reader = BufReader::new(file);
    let mut items = Vec::new();

    for line in reader.lines() {
        let line = line.map_err(|err| LearningError::Storage(err.to_string()))?;
        let trimmed = line.trim();

        if trimmed.is_empty() {
            continue;
        }

        let item = serde_json::from_str::<T>(trimmed)
            .map_err(|err| LearningError::Storage(err.to_string()))?;
        items.push(item);
    }

    Ok(items)
}
