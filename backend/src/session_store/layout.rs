//! Session directory format detection, mixed-store rejection, and side-file cleanup.
use super::error::SessionError;
use super::fs_ops::ensure_root_dir;
use super::types::{BackendKind, StoreMode};
use std::fs;
use std::io;
use std::path::Path;

pub(crate) fn detect_store_kind(dir: &Path, mode: StoreMode) -> Result<BackendKind, SessionError> {
    let _folder = ensure_root_dir(dir)?;
    let sqlite_path = dir.join("sessions.sqlite");

    let has_sqlite = match fs::symlink_metadata(&sqlite_path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(SessionError::Symlink(
                "refusing to open symlinked sessions.sqlite".to_owned(),
            ));
        }
        Ok(_) => true,
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(err) => return Err(SessionError::Io(err)),
    };

    let mut has_json = false;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.ends_with(".json"))
        {
            has_json = true;
            break;
        }
    }

    if has_sqlite && has_json {
        return Err(SessionError::MixedStore(
            "mixed JSON and SQLite session stores are unsafe; migrate offline first".to_owned(),
        ));
    }

    match mode {
        StoreMode::Auto => Ok(if has_sqlite {
            BackendKind::Sqlite
        } else {
            BackendKind::Json
        }),
        StoreMode::Json if has_sqlite => Err(SessionError::MixedStore(
            "cannot open SQLite session directory as JSON".to_owned(),
        )),
        StoreMode::Json => Ok(BackendKind::Json),
        StoreMode::Sqlite if has_json => Err(SessionError::MixedStore(
            "migrate JSON chats offline before enabling SQLite; mixed stores are unsafe".to_owned(),
        )),
        StoreMode::Sqlite => Ok(BackendKind::Sqlite),
    }
}

pub(crate) fn remove_side_files(dir: &Path, id: &str) {
    let dirs = [
        dir.join(".runs").join(id),
        dir.join(".jobs").join(id),
        dir.join(".blobs").join(id),
    ];

    for path in dirs {
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.is_dir() {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }

    let files = [
        dir.join(".context").join(format!("{id}.json")),
        dir.join(".worklists").join(format!("{id}.json")),
        dir.join(".context-keeps").join(format!("{id}.json")),
        dir.join(".meta").join(format!("{id}.json")),
    ];

    for path in files {
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.is_file() {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

pub(crate) fn session_run_bytes(dir: &Path, id: &str) -> u64 {
    let paths = [
        dir.join(".runs").join(id),
        dir.join(".jobs").join(id),
        dir.join(".context").join(format!("{id}.json")),
        dir.join(".worklists").join(format!("{id}.json")),
        dir.join(".context-keeps").join(format!("{id}.json")),
        dir.join(".meta").join(format!("{id}.json")),
        dir.join(".blobs").join(id),
    ];

    paths.iter().map(|path| entry_bytes(path)).sum()
}

fn entry_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };

    if meta.is_file() {
        return meta.len();
    }

    if !meta.is_dir() {
        return 0;
    }

    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };

    entries
        .flatten()
        .map(|entry| entry_bytes(&entry.path()))
        .sum()
}
