//! Relative opens for the read-only session comparisons.
use rusqlite::{Connection, OpenFlags};
use rustix::fs::{openat, Mode, OFlags};
use std::fs::{self, File};
use std::io;
use std::path::Path;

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

pub(crate) fn sqlite_database(dir: &Path) -> Result<Connection, Box<dyn std::error::Error>> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err("expected a session directory".into());
    }

    for entry in fs::read_dir(dir)? {
        if entry?.path().extension().is_some_and(|ext| ext == "json") {
            return Err("mixed session stores".into());
        }
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    Ok(Connection::open_with_flags(
        dir.join("sessions.sqlite"),
        flags,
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
