//! Portable non-Unix (Windows) symlink-resistant filesystem operations.

pub(crate) use super::non_unix_sys::{
    create_dir_private, create_private_file, encode_path_for_uri, is_pid_alive, lock_dir,
    metadata_version, try_lock_dir,
};
#[cfg(not(unix))]
pub(super) use super::non_unix_sys::{is_loop_errno, set_dir_private_mode, wait_shutdown_signal};

use super::non_unix_sys::{ensure_contained, reject_existing_symlink};
use super::{symlink_error, EntryMeta};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Debug, Clone)]
pub(crate) struct Dir {
    pub(super) path: PathBuf,
}

impl Dir {
    pub(crate) fn sync_all(&self) -> io::Result<()> {
        // Directory flushing via FlushFileBuffers is unsupported on Windows.
        Ok(())
    }
}

pub(crate) struct DirLock(pub(super) File);

impl Drop for DirLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(crate) fn open_root_dir(path: &Path) -> io::Result<Dir> {
    let canonical = fs::canonicalize(path)?;
    if !canonical.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "path is not a directory",
        ));
    }

    Ok(Dir { path: canonical })
}

pub(crate) fn open_dir_nofollow(path: &Path) -> io::Result<Dir> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(symlink_error(&path.display().to_string()));
    }

    if !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "path is not a directory",
        ));
    }

    Ok(Dir {
        path: fs::canonicalize(path)?,
    })
}

pub(crate) fn ensure_dir_nofollow(path: &Path) -> io::Result<Dir> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(symlink_error(&path.display().to_string()));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "path is not a directory",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => create_dir_private(path)?,
        Err(error) => return Err(error),
    }

    open_dir_nofollow(path)
}

pub(crate) fn open_subdir_nofollow(parent: &Dir, name: &str) -> io::Result<Dir> {
    let target = resolve_child_nofollow(parent, name, true)?;

    Ok(Dir {
        path: fs::canonicalize(&target)?,
    })
}

pub(crate) fn ensure_subdir_nofollow(parent: &Dir, name: &str) -> io::Result<Dir> {
    let target = parent.path.join(name);

    match fs::create_dir(&target) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }

    open_subdir_nofollow(parent, name)
}

pub(crate) fn open_file_nofollow(path: &Path) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(symlink_error(&path.display().to_string()));
    }

    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }

    File::open(path)
}

pub(crate) fn open_regular_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    let target = resolve_child_nofollow(parent, name, false)?;
    File::open(&target)
}

pub(crate) fn open_file_append_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    let target = parent.path.join(name);
    reject_existing_symlink(&target, name)?;

    OpenOptions::new().create(true).append(true).open(&target)
}

pub(crate) fn open_file_rw_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    let target = resolve_child_nofollow(parent, name, false)?;
    OpenOptions::new().read(true).write(true).open(&target)
}

fn resolve_child_nofollow(parent: &Dir, name: &str, expect_dir: bool) -> io::Result<PathBuf> {
    let target = parent.path.join(name);
    let meta = fs::symlink_metadata(&target)?;

    if meta.file_type().is_symlink() {
        return Err(symlink_error(name));
    }

    if expect_dir && !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "expected a directory",
        ));
    }

    if !expect_dir && !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }

    ensure_contained(&parent.path, &target)?;
    Ok(target)
}

pub(crate) fn entry_meta_nofollow(parent: &Dir, name: &str) -> io::Result<Option<EntryMeta>> {
    let target = parent.path.join(name);
    let meta = match fs::symlink_metadata(&target) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    Ok(Some(EntryMeta {
        is_symlink: meta.file_type().is_symlink(),
        is_regular: meta.is_file(),
        size: meta.len(),
        version: metadata_version(&meta),
    }))
}

pub(crate) fn unlink_nofollow(parent: &Dir, name: &str) -> io::Result<Option<EntryMeta>> {
    let Some(meta) = entry_meta_nofollow(parent, name)? else {
        return Ok(None);
    };

    if meta.is_symlink {
        return Err(symlink_error(name));
    }

    match fs::remove_file(parent.path.join(name)) {
        Ok(()) => Ok(Some(meta)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn write_atomic(
    dir: &Dir,
    dir_path: &Path,
    filename: &str,
    bytes: &[u8],
) -> io::Result<String> {
    if let Some(meta) = entry_meta_nofollow(dir, filename)? {
        if meta.is_symlink {
            return Err(symlink_error(filename));
        }

        if !meta.is_regular {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a regular file",
            ));
        }
    }

    let mut temp = NamedTempFile::new_in(dir_path)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;

    let version = metadata_version(&temp.as_file().metadata()?);
    temp.persist(dir_path.join(filename))
        .map_err(|error| error.error)?;
    dir.sync_all()?;

    Ok(version)
}
