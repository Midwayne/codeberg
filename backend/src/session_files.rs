//! Relative opens for the read-only session comparisons.
use crate::platform::{self, encode_path_for_uri, entry_meta_nofollow, try_lock_dir, Dir, DirLock};
use rusqlite::{Connection, OpenFlags};
use std::fs::{self, File};
use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// Directory handle paired with its exclusive advisory lock guard.
pub(crate) struct LockedDir {
    dir: Dir,
    _lock: DirLock,
}

impl Deref for LockedDir {
    type Target = Dir;

    fn deref(&self) -> &Self::Target {
        &self.dir
    }
}

pub(crate) fn directory(dir: &Path) -> io::Result<Dir> {
    platform::open_dir_nofollow(dir)
}

/// Cooperating offline operations hold the session directory until they finish.
/// This advisory lock cannot exclude a live Node writer or directory replacement.
pub(crate) fn lock_session_directory(dir: &Path) -> io::Result<LockedDir> {
    let (dir, lock) = try_lock_dir(dir)?;
    Ok(LockedDir { dir, _lock: lock })
}

pub(crate) fn json_directory(dir: &Path) -> io::Result<Dir> {
    let folder = directory(dir)?;

    match entry_meta_nofollow(&folder, "sessions.sqlite")? {
        None => Ok(folder),
        Some(_) => Err(io::ErrorKind::InvalidInput.into()),
    }
}

pub(crate) fn subdirectory(dir: &Dir, name: &str) -> io::Result<Dir> {
    platform::open_subdir_nofollow(dir, name)
}

pub(crate) fn regular(dir: &Dir, name: &str) -> io::Result<File> {
    platform::open_regular_nofollow(dir, name)
}

fn sqlite_path(dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err("expected a session directory".into());
    }

    for entry in fs::read_dir(dir)? {
        if entry?.path().extension().is_some_and(|ext| ext == "json") {
            return Err("mixed session stores".into());
        }
    }

    Ok(fs::canonicalize(dir)?.join("sessions.sqlite"))
}

const READ_ONLY: OpenFlags =
    OpenFlags::SQLITE_OPEN_READ_ONLY.union(OpenFlags::SQLITE_OPEN_NOFOLLOW);

pub(crate) fn sqlite_database(dir: &Path) -> Result<Connection, Box<dyn std::error::Error>> {
    Ok(Connection::open_with_flags(sqlite_path(dir)?, READ_ONLY)?)
}

/// Only for isolated, quiescent snapshots. Immutable mode would ignore
/// transactions in a WAL, so never open a copy with pending journal files.
pub(crate) fn sqlite_snapshot(dir: &Path) -> Result<Connection, Box<dyn std::error::Error>> {
    let path = sqlite_path(dir)?;
    for name in [
        "sessions.sqlite-wal",
        "sessions.sqlite-shm",
        "sessions.sqlite-journal",
    ] {
        match dir.join(name).symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
            Ok(_) => return Err("expected an offline SQLite snapshot without sidecars".into()),
        }
    }

    let encoded = encode_path_for_uri(&path);
    let uri = format!("file:{encoded}?immutable=1");
    Ok(Connection::open_with_flags(
        uri,
        READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?)
}

pub(crate) fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(crate) fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
