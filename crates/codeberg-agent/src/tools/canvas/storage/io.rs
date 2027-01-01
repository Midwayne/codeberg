//! Platform-specific symlink-safe file opening and directory preparation for canvas storage.

use super::super::error::{CanvasError, CanvasResult};
#[cfg(unix)]
use rustix::fs::{openat, Mode, OFlags};
use std::fs::{self, File};
use std::io;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

#[cfg(unix)]
const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

#[cfg(unix)]
pub(super) fn open_canvas_file_nofollow(root: &Path, filename: &str) -> CanvasResult<Option<File>> {
    let dir = match rustix::fs::open(root, READ_FLAGS | OFlags::DIRECTORY, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(err) if err == rustix::io::Errno::NOENT => return Ok(None),
        Err(err) => {
            return Err(CanvasError::Unavailable(format!(
                "Cannot read canvas data: {err}"
            )));
        }
    };

    let file = match openat(&dir, filename, READ_FLAGS, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(err) if err == rustix::io::Errno::NOENT => return Ok(None),
        Err(err) => {
            return Err(CanvasError::Unavailable(format!(
                "Cannot read canvas data: {err}"
            )));
        }
    };

    ensure_regular_file(file)
}

#[cfg(not(unix))]
pub(super) fn open_canvas_file_nofollow(root: &Path, filename: &str) -> CanvasResult<Option<File>> {
    let root_meta = match fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(CanvasError::Unavailable(format!(
                "Cannot read canvas data: {err}"
            )));
        }
    };

    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(CanvasError::Unavailable(
            "Cannot read canvas data: invalid canvas directory.".to_owned(),
        ));
    }

    let path = root.join(filename);
    let file_meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(CanvasError::Unavailable(format!(
                "Cannot read canvas data: {err}"
            )));
        }
    };

    if file_meta.file_type().is_symlink() || !file_meta.is_file() {
        return Err(CanvasError::Unavailable(
            "Cannot read canvas data: expected a regular file.".to_owned(),
        ));
    }

    let canon_root = fs::canonicalize(root)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot read canvas data: {err}")))?;
    let canon_path = fs::canonicalize(&path)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot read canvas data: {err}")))?;

    if !canon_path.starts_with(&canon_root) {
        return Err(CanvasError::Unavailable(
            "Cannot read canvas data: path escapes canvas directory.".to_owned(),
        ));
    }

    let file = File::open(&path)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot read canvas data: {err}")))?;

    ensure_regular_file(file)
}

#[cfg(unix)]
pub(super) fn prepare_dir_nofollow(dir: &Path) -> io::Result<Option<File>> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;

    let handle = File::from(rustix::fs::open(
        dir,
        READ_FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?);

    Ok(Some(handle))
}

#[cfg(not(unix))]
pub(super) fn prepare_dir_nofollow(dir: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(dir)?;

    let meta = fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing to write through symlink directory",
        ));
    }

    Ok(None)
}

fn ensure_regular_file(file: File) -> CanvasResult<Option<File>> {
    let is_regular = file
        .metadata()
        .map(|meta| meta.is_file())
        .map_err(|err| CanvasError::Unavailable(format!("Cannot read canvas data: {err}")))?;

    if !is_regular {
        return Err(CanvasError::Unavailable(
            "Cannot read canvas data: expected a regular file.".to_owned(),
        ));
    }

    Ok(Some(file))
}
