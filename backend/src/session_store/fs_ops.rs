//! Safe symlink-resistant filesystem primitives, atomic writes, and checked unlinks.
use super::error::SessionError;
use crate::platform::{self, Dir};
use std::fs::File;
use std::io;
use std::path::Path;

fn map_io(error: io::Error, context: &str) -> SessionError {
    if platform::is_symlink_error(&error) {
        return SessionError::Symlink(format!("refusing to follow symlink at {context}"));
    }

    SessionError::Io(error)
}

pub(crate) fn ensure_root_dir(dir: &Path) -> Result<Dir, SessionError> {
    platform::ensure_dir_nofollow(dir).map_err(|error| map_io(error, &dir.display().to_string()))
}

pub(crate) fn open_dir_nofollow(dir: &Path) -> Result<Dir, SessionError> {
    platform::open_dir_nofollow(dir).map_err(|error| map_io(error, &dir.display().to_string()))
}

pub(crate) fn ensure_subdir_nofollow(parent: &Dir, name: &str) -> Result<Dir, SessionError> {
    platform::ensure_subdir_nofollow(parent, name).map_err(|error| map_io(error, name))
}

pub(crate) fn open_subdir_nofollow(parent: &Dir, name: &str) -> Result<Dir, SessionError> {
    platform::open_subdir_nofollow(parent, name).map_err(|error| map_io(error, name))
}

pub(crate) fn open_regular_nofollow(
    parent: &Dir,
    name: &str,
) -> Result<Option<File>, SessionError> {
    match platform::open_regular_nofollow(parent, name) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(map_io(error, name)),
    }
}

pub(crate) fn file_version(file: &File) -> io::Result<String> {
    platform::file_version(file)
}

pub(crate) fn entry_version(parent: &Dir, name: &str) -> Result<Option<String>, SessionError> {
    let Some(meta) = platform::entry_meta_nofollow(parent, name).map_err(|e| map_io(e, name))?
    else {
        return Ok(None);
    };

    if meta.is_symlink {
        return Err(SessionError::Symlink(format!(
            "refusing to access symlink '{name}'"
        )));
    }

    if !meta.is_regular {
        return Err(SessionError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected regular file at '{name}'"),
        )));
    }

    Ok(Some(meta.version))
}

pub(crate) fn write_atomic_checked(
    parent_fd: &Dir,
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

    platform::write_atomic(parent_fd, parent_path, name, bytes).map_err(|error| map_io(error, name))
}

pub(crate) fn unlink_primary_checked(
    parent_fd: &Dir,
    name: &str,
    expected_revision: Option<&str>,
) -> Result<Option<u64>, SessionError> {
    let meta = match platform::entry_meta_nofollow(parent_fd, name) {
        Ok(Some(meta)) => meta,
        Ok(None) => {
            if expected_revision.is_some() {
                return Err(SessionError::Conflict(
                    "chat changed during delete, reload before retrying".to_owned(),
                ));
            }
            return Ok(None);
        }
        Err(error) => return Err(map_io(error, name)),
    };

    if meta.is_symlink {
        return Err(SessionError::Symlink(format!(
            "refusing to unlink symlink '{name}'"
        )));
    }

    if let Some(expected) = expected_revision {
        if meta.version != expected {
            return Err(SessionError::Conflict(
                "chat changed during delete, reload before retrying".to_owned(),
            ));
        }
    }

    match platform::unlink_nofollow(parent_fd, name) {
        Ok(Some(removed)) => Ok(Some(removed.size)),
        Ok(None) => Ok(None),
        Err(error) => Err(map_io(error, name)),
    }
}
