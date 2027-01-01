//! Relative opens for the read-only session comparisons.
use percent_encoding::{percent_encode, NON_ALPHANUMERIC};
use rusqlite::{Connection, OpenFlags};
use rustix::fs::{openat, Mode, OFlags};
use std::fs::{self, File};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

pub(crate) fn directory(dir: &Path) -> io::Result<File> {
    Ok(File::from(rustix::fs::open(
        dir,
        FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?))
}

/// Cooperating offline operations hold the session directory until they finish.
/// This advisory lock cannot exclude a live Node writer or directory replacement.
pub(crate) fn lock_session_directory(dir: &Path) -> io::Result<File> {
    let folder = directory(dir)?;
    folder.try_lock()?;

    Ok(folder)
}

pub(crate) fn json_directory(dir: &Path) -> io::Result<File> {
    let folder = directory(dir)?;

    match rustix::fs::statat(
        &folder,
        "sessions.sqlite",
        rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
    ) {
        Err(rustix::io::Errno::NOENT) => Ok(folder),
        Err(error) => Err(error.into()),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
    }
}

pub(crate) fn subdirectory(dir: &File, name: &str) -> io::Result<File> {
    Ok(File::from(openat(
        dir,
        name,
        FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?))
}

pub(crate) fn regular(dir: &File, name: &str) -> io::Result<File> {
    let file = File::from(openat(dir, name, FLAGS, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    Ok(file)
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

    const SAFE: percent_encoding::AsciiSet = NON_ALPHANUMERIC.remove(b'/').remove(b'.');
    let encoded = percent_encode(path.as_os_str().as_bytes(), &SAFE);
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
