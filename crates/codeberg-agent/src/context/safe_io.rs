//! Symlink-safe file open helpers using `O_NOFOLLOW` on Unix and reparse-point checks on Windows.

use std::fs::{File, Metadata, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;

use super::path::ContextError;

/// Open mode for symlink-safe writes inside `ContextStore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WriteOpenMode {
    Truncate,
    Append,
    CreateNew,
}

/// Returns `true` when `meta` describes a symbolic link or Windows reparse point.
pub(super) fn is_symlink_or_reparse(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }

    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Opens a regular file for reading without following symbolic links.
pub(super) fn open_read_nofollow(path: &Path) -> Result<File, ContextError> {
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;

        let flags = rustix::fs::OFlags::NOFOLLOW.bits() as i32;

        OpenOptions::new()
            .read(true)
            .custom_flags(flags)
            .open(path)
            .map_err(|err| map_open_error(path, err))?
    };

    #[cfg(not(unix))]
    let file = {
        let meta = std::fs::symlink_metadata(path)?;

        if is_symlink_or_reparse(&meta) {
            return Err(ContextError::PathDenied(path.display().to_string()));
        }

        File::open(path)?
    };

    let meta = file.metadata()?;

    if !meta.is_file() {
        return Err(ContextError::Unreadable(path.display().to_string()));
    }

    Ok(file)
}

/// Opens or creates a regular file for writing without following symbolic links.
///
/// Returns `Ok(None)` only for `WriteOpenMode::CreateNew` when the file already exists.
pub(super) fn open_write_nofollow(
    path: &Path,
    mode: WriteOpenMode,
) -> Result<Option<File>, ContextError> {
    #[cfg(not(unix))]
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if is_symlink_or_reparse(&meta) {
            return Err(ContextError::PathDenied(path.display().to_string()));
        }
    }

    let mut opts = OpenOptions::new();
    opts.write(true);

    match mode {
        WriteOpenMode::Truncate => {
            opts.create(true).truncate(true);
        }
        WriteOpenMode::Append => {
            opts.create(true).append(true);
        }
        WriteOpenMode::CreateNew => {
            opts.create_new(true);
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        let flags = rustix::fs::OFlags::NOFOLLOW.bits() as i32;
        opts.custom_flags(flags);
    }

    let file = match opts.open(path) {
        Ok(file) => file,
        Err(err) if mode == WriteOpenMode::CreateNew && err.kind() == ErrorKind::AlreadyExists => {
            return Ok(None);
        }
        Err(err) => return Err(map_open_error(path, err)),
    };

    let meta = file.metadata()?;

    if !meta.is_file() {
        return Err(ContextError::PathDenied(path.display().to_string()));
    }

    Ok(Some(file))
}

#[cfg(unix)]
fn map_open_error(path: &Path, err: std::io::Error) -> ContextError {
    if err.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error()) {
        return ContextError::PathDenied(path.display().to_string());
    }

    ContextError::Io(err)
}

#[cfg(not(unix))]
fn map_open_error(_path: &Path, err: std::io::Error) -> ContextError {
    ContextError::Io(err)
}
