//! Shared symlink-safe, bounded, atomic JSON file operations for schedules and background jobs.

use super::ScheduleError;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use tempfile::NamedTempFile;

#[cfg(unix)]
use rustix::fs::{openat, statat, AtFlags, FileType, Mode, OFlags};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

pub const MAX_RECORD_BYTES: u64 = 32 * 1024 * 1024;

#[cfg(unix)]
const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

#[cfg(unix)]
pub(crate) fn open_dir_nofollow(path: &Path) -> io::Result<Option<File>> {
    match rustix::fs::open(path, READ_FLAGS | OFlags::DIRECTORY, Mode::empty()) {
        Ok(fd) => Ok(Some(File::from(fd))),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

#[cfg(not(unix))]
pub(crate) fn open_dir_nofollow(path: &Path) -> io::Result<Option<File>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(Some(File::open(path)?)),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

#[cfg(unix)]
pub(crate) fn open_subdir_nofollow(parent: &File, name: &str) -> io::Result<Option<File>> {
    match openat(parent, name, READ_FLAGS | OFlags::DIRECTORY, Mode::empty()) {
        Ok(fd) => Ok(Some(File::from(fd))),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

#[cfg(unix)]
pub(crate) fn read_regular_nofollow(parent: &File, name: &str) -> io::Result<Option<Vec<u8>>> {
    let file = match openat(parent, name, READ_FLAGS, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    read_bounded_file(file)
}

#[cfg(not(unix))]
pub(crate) fn read_regular_path(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };

    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    read_bounded_file(File::open(path)?)
}

fn read_bounded_file(file: File) -> io::Result<Option<Vec<u8>>> {
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let mut bytes = Vec::new();
    file.take(MAX_RECORD_BYTES + 1).read_to_end(&mut bytes)?;

    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }

    Ok(Some(bytes))
}

/// Ensures `sessions_dir` and each relative subdirectory component exist without following symlinks.
pub(crate) fn ensure_nested_dir(sessions_dir: &Path, segments: &[&str]) -> io::Result<File> {
    fs::create_dir_all(sessions_dir)?;

    let mut current_path = sessions_dir.to_path_buf();
    let mut current = open_dir_nofollow(&current_path)?.ok_or(io::ErrorKind::NotFound)?;

    for segment in segments {
        current_path.push(segment);

        match fs::create_dir(&current_path) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }

        #[cfg(unix)]
        {
            current = open_subdir_nofollow(&current, segment)?.ok_or(io::ErrorKind::NotFound)?;
        }

        #[cfg(not(unix))]
        {
            current = open_dir_nofollow(&current_path)?.ok_or(io::ErrorKind::NotFound)?;
        }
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

    let Some(lock_dir) = open_dir_nofollow(sessions_dir)? else {
        return op();
    };

    lock_dir.lock()?;
    let result = op();
    let _ = lock_dir.unlock();

    result
}

/// Atomically writes pretty-printed JSON with `sync_all`, symlink rejection on target, and dir sync.
pub(crate) fn write_json_atomic<T: Serialize + ?Sized>(
    dir_handle: &File,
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

    reject_symlink_target(dir_handle, dir_path, file_name)?;

    let mut temp = NamedTempFile::new_in(dir_path)?;

    #[cfg(unix)]
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;

    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(dir_path.join(file_name))
        .map_err(|err| err.error)?;
    dir_handle.sync_all()?;

    Ok(())
}

#[cfg(unix)]
fn reject_symlink_target(dir_handle: &File, _dir_path: &Path, name: &str) -> io::Result<()> {
    match statat(dir_handle, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(rustix::io::Errno::NOENT) => Ok(()),
        Err(err) => Err(err.into()),
        Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile => Ok(()),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(not(unix))]
fn reject_symlink_target(_dir_handle: &File, dir_path: &Path, name: &str) -> io::Result<()> {
    match fs::symlink_metadata(dir_path.join(name)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
    }
}
