//! Safe `O_NOFOLLOW` filesystem primitives, atomic writes, and checked unlinks.
use super::error::SessionError;
use rustix::fs::{mkdirat, openat, statat, unlinkat, AtFlags, FileType, Mode, OFlags};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;
use tempfile::NamedTempFile;

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::DIRECTORY);

const FILE_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

pub(crate) fn map_errno(errno: rustix::io::Errno, context: &str) -> SessionError {
    if errno == rustix::io::Errno::LOOP {
        return SessionError::Symlink(format!("refusing to follow symlink at {context}"));
    }

    SessionError::Io(io::Error::from(errno))
}

pub(crate) fn ensure_root_dir(dir: &Path) -> Result<File, SessionError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(SessionError::Symlink(format!(
                "session directory '{}' is a symlink",
                dir.display()
            )));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(SessionError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session path is not a directory",
            )));
        }
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        Err(err) => return Err(SessionError::Io(err)),
    }

    open_dir_nofollow(dir)
}

pub(crate) fn open_dir_nofollow(dir: &Path) -> Result<File, SessionError> {
    rustix::fs::open(dir, DIR_FLAGS, Mode::empty())
        .map(File::from)
        .map_err(|errno| map_errno(errno, &dir.display().to_string()))
}

pub(crate) fn ensure_subdir_nofollow(parent: &File, name: &str) -> Result<File, SessionError> {
    match mkdirat(parent, name, Mode::from_raw_mode(0o700)) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => {}
        Err(errno) => return Err(map_errno(errno, name)),
    }

    open_subdir_nofollow(parent, name)
}

pub(crate) fn open_subdir_nofollow(parent: &File, name: &str) -> Result<File, SessionError> {
    openat(parent, name, DIR_FLAGS, Mode::empty())
        .map(File::from)
        .map_err(|errno| map_errno(errno, name))
}

pub(crate) fn open_regular_nofollow(
    parent: &File,
    name: &str,
) -> Result<Option<File>, SessionError> {
    let file = match openat(parent, name, FILE_FLAGS, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(errno) => return Err(map_errno(errno, name)),
    };

    if !file.metadata()?.is_file() {
        return Err(SessionError::Symlink(format!(
            "expected regular file at '{name}'"
        )));
    }

    Ok(Some(file))
}

pub(crate) fn file_version(file: &File) -> io::Result<String> {
    let info = file.metadata()?;
    let nanos = i128::from(info.mtime()) * 1_000_000_000 + i128::from(info.mtime_nsec());

    Ok(format!("{}:{}:{nanos}", info.ino(), info.size()))
}

pub(crate) fn entry_version(parent: &File, name: &str) -> Result<Option<String>, SessionError> {
    let stat = match statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(errno) => return Err(map_errno(errno, name)),
    };

    let kind = FileType::from_raw_mode(stat.st_mode);
    if kind == FileType::Symlink {
        return Err(SessionError::Symlink(format!(
            "refusing to access symlink '{name}'"
        )));
    }

    if kind != FileType::RegularFile {
        return Err(SessionError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected regular file at '{name}'"),
        )));
    }

    let nanos = i128::from(stat.st_mtime) * 1_000_000_000 + i128::from(stat.st_mtime_nsec);
    Ok(Some(format!("{}:{}:{nanos}", stat.st_ino, stat.st_size)))
}

pub(crate) fn write_atomic_checked(
    parent_fd: &File,
    parent_path: &Path,
    name: &str,
    bytes: &[u8],
    expected_revision: Option<&str>,
) -> Result<String, SessionError> {
    let current = entry_version(parent_fd, name)?;

    if let Some(expected) = expected_revision {
        if current.as_deref() != Some(expected) {
            return Err(SessionError::Conflict(
                "chat changed during save, reload before retrying".to_owned(),
            ));
        }
    }

    let mut temp = NamedTempFile::new_in(parent_path)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;

    let version = file_version(temp.as_file())?;

    temp.persist(parent_path.join(name))
        .map_err(|err| SessionError::Io(err.error))?;
    parent_fd.sync_all()?;

    Ok(version)
}

pub(crate) fn unlink_primary_checked(
    parent_fd: &File,
    name: &str,
    expected_revision: Option<&str>,
) -> Result<Option<u64>, SessionError> {
    let stat = match statat(parent_fd, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(rustix::io::Errno::NOENT) => {
            if expected_revision.is_some() {
                return Err(SessionError::Conflict(
                    "chat changed during delete, reload before retrying".to_owned(),
                ));
            }
            return Ok(None);
        }
        Err(errno) => return Err(map_errno(errno, name)),
    };

    if FileType::from_raw_mode(stat.st_mode) == FileType::Symlink {
        return Err(SessionError::Symlink(format!(
            "refusing to unlink symlink '{name}'"
        )));
    }

    if let Some(expected) = expected_revision {
        let nanos = i128::from(stat.st_mtime) * 1_000_000_000 + i128::from(stat.st_mtime_nsec);
        if format!("{}:{}:{nanos}", stat.st_ino, stat.st_size) != expected {
            return Err(SessionError::Conflict(
                "chat changed during delete, reload before retrying".to_owned(),
            ));
        }
    }

    match unlinkat(parent_fd, name, AtFlags::empty()) {
        Ok(()) => {}
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(errno) => return Err(map_errno(errno, name)),
    }

    let _ = parent_fd.sync_all();

    Ok(Some(stat.st_size as u64))
}
