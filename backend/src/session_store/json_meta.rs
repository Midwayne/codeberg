//! JSON session file reader, version-checked `.meta/` sidecar cache, and listing helpers.
use super::domain::meta_of;
use super::error::SessionError;
use super::fs_ops::{
    ensure_subdir_nofollow, entry_version, file_version, open_regular_nofollow,
    open_subdir_nofollow, write_atomic_checked,
};
use super::types::{CachedMeta, SessionMeta, SessionRecord};
use crate::platform::Dir;
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Mutex;

const MAX_SIDECAR_BYTES: u64 = 1024 * 1024;

pub(crate) fn load_stored_record(
    dir_fd: &Dir,
    id: &str,
) -> Result<Option<(SessionRecord, String)>, SessionError> {
    let file_name = format!("{id}.json");
    let Some(file) = open_regular_nofollow(dir_fd, &file_name)? else {
        return Ok(None);
    };

    let version = file_version(&file)?;
    let record: SessionRecord = serde_json::from_reader(BufReader::new(file))?;

    if record.id != id {
        return Err(SessionError::Corrupt(format!(
            "chat id '{}' does not match file '{file_name}'",
            record.id
        )));
    }

    Ok(Some((record, version)))
}

pub(crate) fn store_sidecar(
    dir_fd: &Dir,
    dir_path: &Path,
    cache: &Mutex<HashMap<String, CachedMeta>>,
    id: &str,
    cached: CachedMeta,
) {
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(id.to_owned(), cached.clone());

    if let Ok(meta_fd) = ensure_subdir_nofollow(dir_fd, ".meta") {
        if let Ok(bytes) = serde_json::to_vec(&cached) {
            let meta_dir = dir_path.join(".meta");
            let _ = write_atomic_checked(&meta_fd, &meta_dir, &format!("{id}.json"), &bytes, None);
        }
    }
}

pub(crate) fn read_sidecar_file(dir_fd: &Dir, id: &str) -> Option<CachedMeta> {
    let meta_fd = open_subdir_nofollow(dir_fd, ".meta").ok()?;
    let file = open_regular_nofollow(&meta_fd, &format!("{id}.json")).ok()??;

    let mut bytes = Vec::new();
    file.take(MAX_SIDECAR_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;

    if bytes.len() as u64 > MAX_SIDECAR_BYTES {
        return None;
    }

    serde_json::from_slice(&bytes).ok()
}

pub(crate) fn read_meta_checked(
    dir_fd: &Dir,
    dir_path: &Path,
    cache: &Mutex<HashMap<String, CachedMeta>>,
    id: &str,
) -> Result<Option<SessionMeta>, SessionError> {
    let name = format!("{id}.json");
    let Some(version) = entry_version(dir_fd, &name)? else {
        cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
        return Ok(None);
    };

    if let Some(cached) = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(id)
        .filter(|entry| entry.version == version)
        .cloned()
    {
        return Ok(Some(cached.meta));
    }

    if let Some(saved) = read_sidecar_file(dir_fd, id) {
        if saved.version == version && saved.meta.id == id {
            let meta = saved.meta.clone();
            cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(id.to_owned(), saved);
            return Ok(Some(meta));
        }
    }

    let Some((record, loaded_version)) = load_stored_record(dir_fd, id)? else {
        return Ok(None);
    };

    let meta = meta_of(&record);
    if loaded_version == version && entry_version(dir_fd, &name)? == Some(version.clone()) {
        store_sidecar(
            dir_fd,
            dir_path,
            cache,
            id,
            CachedMeta {
                version,
                meta: meta.clone(),
                saved_run_id: None,
            },
        );
    }

    Ok(Some(meta))
}

pub(crate) fn has_saved_run_checked(
    dir_fd: &Dir,
    cache: &Mutex<HashMap<String, CachedMeta>>,
    meta: &SessionMeta,
) -> Result<bool, SessionError> {
    let Some(run_id) = meta.server_run_id.as_deref() else {
        return Ok(false);
    };

    let Some(version) = entry_version(dir_fd, &format!("{}.json", meta.id))? else {
        return Ok(false);
    };

    let cached = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&meta.id)
        .cloned()
        .or_else(|| read_sidecar_file(dir_fd, &meta.id));

    Ok(cached.is_some_and(|entry| {
        entry.version == version
            && entry.meta == *meta
            && entry.saved_run_id.as_deref() == Some(run_id)
    }))
}

pub(crate) fn remember_saved_run_checked(
    dir_fd: &Dir,
    dir_path: &Path,
    cache: &Mutex<HashMap<String, CachedMeta>>,
    meta: &SessionMeta,
) -> Result<(), SessionError> {
    let Some(version) = entry_version(dir_fd, &format!("{}.json", meta.id))? else {
        return Ok(());
    };

    let matches_cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&meta.id)
        .is_some_and(|entry| entry.version == version && entry.meta == *meta);

    if !matches_cache {
        return Ok(());
    }

    store_sidecar(
        dir_fd,
        dir_path,
        cache,
        &meta.id,
        CachedMeta {
            version,
            meta: meta.clone(),
            saved_run_id: meta.server_run_id.clone(),
        },
    );

    Ok(())
}
