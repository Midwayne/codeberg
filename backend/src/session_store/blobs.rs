//! Content-addressed blob spilling, restoration, and grace-period pruning for JSON sessions.
use super::domain::sha256_hex;
use super::error::SessionError;
use super::fs_ops::{
    ensure_subdir_nofollow, open_regular_nofollow, open_subdir_nofollow, write_atomic_checked,
};
use crate::platform::Dir;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{self, FileTimes};
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

pub const SPILL_CHARS: usize = 256 * 1024;

const BLOB_KEY: &str = "$codebergBlob";
const MISSING_NOTICE: &str = "[This content could not be found on disk.]";
const PRUNE_GRACE: Duration = Duration::from_secs(10 * 60);

pub(crate) fn spill_messages(
    dir_fd: &Dir,
    dir_path: &Path,
    id: &str,
    messages: &[Value],
) -> Result<(Vec<Value>, HashSet<String>), SessionError> {
    let mut blobs = HashMap::new();
    let replaced: Vec<Value> = messages
        .iter()
        .map(|value| replace_large_strings(value, &mut blobs))
        .collect();

    if !blobs.is_empty() {
        let blobs_root = ensure_subdir_nofollow(dir_fd, ".blobs")?;
        let chat_fd = ensure_subdir_nofollow(&blobs_root, id)?;
        let chat_path = dir_path.join(".blobs").join(id);

        for (digest, text) in &blobs {
            let file_name = format!("{digest}.txt");
            if let Some(existing) = open_regular_nofollow(&chat_fd, &file_name)? {
                let _ = existing.set_times(FileTimes::new().set_modified(SystemTime::now()));
                continue;
            }

            write_atomic_checked(&chat_fd, &chat_path, &file_name, text.as_bytes(), None)?;
        }
    }

    Ok((replaced, blobs.into_keys().collect()))
}

pub(crate) fn restore_messages(
    dir_fd: &Dir,
    id: &str,
    messages: &mut [Value],
) -> Result<(), SessionError> {
    let mut cache = HashMap::new();

    for message in messages {
        restore_value(dir_fd, id, message, &mut cache)?;
    }

    Ok(())
}

pub(crate) fn prune_blobs(dir_path: &Path, id: &str, keep: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(dir_path.join(".blobs").join(id)) else {
        return;
    };

    let now = SystemTime::now();

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };

        if keep.contains(name_str.strip_suffix(".txt").unwrap_or(name_str)) {
            continue;
        }

        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };

        let expired = meta.is_file()
            && meta
                .modified()
                .ok()
                .and_then(|mtime| now.duration_since(mtime).ok())
                .is_some_and(|age| age > PRUNE_GRACE);

        if expired {
            let _ = fs::remove_file(path);
        }
    }
}

fn replace_large_strings(value: &Value, found: &mut HashMap<String, String>) -> Value {
    match value {
        Value::String(text) if text.encode_utf16().count() >= SPILL_CHARS => {
            let digest = sha256_hex(text.as_bytes());
            found.entry(digest.clone()).or_insert_with(|| text.clone());
            json!({ BLOB_KEY: digest })
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| replace_large_strings(item, found))
                .collect(),
        ),
        Value::Object(map) => {
            let mut next = serde_json::Map::with_capacity(map.len());
            for (key, item) in map {
                next.insert(key.clone(), replace_large_strings(item, found));
            }
            Value::Object(next)
        }
        other => other.clone(),
    }
}

fn restore_value(
    dir_fd: &Dir,
    id: &str,
    value: &mut Value,
    cache: &mut HashMap<String, String>,
) -> Result<(), SessionError> {
    if let Some(digest) = blob_ref(value) {
        let text = match cache.get(digest) {
            Some(cached) => cached.clone(),
            None => {
                let loaded = read_blob(dir_fd, id, digest)?;
                cache.insert(digest.to_owned(), loaded.clone());
                loaded
            }
        };

        *value = Value::String(text);
        return Ok(());
    }

    match value {
        Value::Array(items) => {
            for item in items {
                restore_value(dir_fd, id, item, cache)?;
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                restore_value(dir_fd, id, item, cache)?;
            }
        }
        _ => {}
    }

    Ok(())
}

fn read_blob(dir_fd: &Dir, id: &str, digest: &str) -> Result<String, SessionError> {
    let blobs_root = match open_subdir_nofollow(dir_fd, ".blobs") {
        Ok(fd) => fd,
        Err(SessionError::Io(err)) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(MISSING_NOTICE.to_owned());
        }
        Err(err) => return Err(err),
    };

    let chat_fd = match open_subdir_nofollow(&blobs_root, id) {
        Ok(fd) => fd,
        Err(SessionError::Io(err)) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(MISSING_NOTICE.to_owned());
        }
        Err(err) => return Err(err),
    };

    match open_regular_nofollow(&chat_fd, &format!("{digest}.txt"))? {
        Some(file) => Ok(io::read_to_string(file)?),
        None => Ok(MISSING_NOTICE.to_owned()),
    }
}

fn blob_ref(value: &Value) -> Option<&str> {
    let map = value.as_object()?;
    if map.len() != 1 {
        return None;
    }

    let digest = map.get(BLOB_KEY)?.as_str()?;
    let valid = digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'));

    valid.then_some(digest)
}
