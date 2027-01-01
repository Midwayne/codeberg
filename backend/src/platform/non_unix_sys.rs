//! Portable non-Unix (Windows) locking, PID lookup, shutdown signal, and URI helpers.

use super::non_unix::{open_dir_nofollow, Dir, DirLock};
use super::symlink_error;
use percent_encoding::{percent_encode, AsciiSet, NON_ALPHANUMERIC};
use std::fs::{self, File, OpenOptions};
use std::io;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::UNIX_EPOCH;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const URI_SAFE: AsciiSet = NON_ALPHANUMERIC.remove(b'/').remove(b'.').remove(b':');
const DIR_LOCK_NAME: &str = ".codeberg-dir.lock";
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[cfg(not(unix))]
pub(super) fn is_loop_errno(_error: &io::Error) -> bool {
    false
}

pub(crate) fn create_dir_private(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).create(path)
}

#[cfg(not(unix))]
pub(super) fn set_dir_private_mode(_path: &Path) -> io::Result<()> {
    Ok(())
}

pub(crate) fn create_private_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

pub(crate) fn metadata_version(meta: &fs::Metadata) -> String {
    let nanos = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0i128, |elapsed| elapsed.as_nanos() as i128);

    format!("0:{}:{nanos}", meta.len())
}

pub(crate) fn try_lock_dir(path: &Path) -> io::Result<(Dir, DirLock)> {
    let dir = open_dir_nofollow(path)?;
    let lock_file = open_lock_file(&dir.path)?;
    lock_file.try_lock()?;

    Ok((dir, DirLock(lock_file)))
}

pub(crate) fn lock_dir(path: &Path) -> io::Result<(Dir, DirLock)> {
    let dir = open_dir_nofollow(path)?;
    let lock_file = open_lock_file(&dir.path)?;
    lock_file.lock()?;

    Ok((dir, DirLock(lock_file)))
}

pub(crate) fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }

    let mut system = System::new();
    let target = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[target]),
        true,
        ProcessRefreshKind::nothing(),
    );

    system.process(target).is_some()
}

#[cfg(not(unix))]
pub(super) async fn wait_shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

pub(crate) fn encode_path_for_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let normalized = stripped.replace('\\', "/");
    let rooted = if normalized.starts_with('/') {
        normalized
    } else {
        format!("/{normalized}")
    };

    percent_encode(rooted.as_bytes(), &URI_SAFE).to_string()
}

pub(super) fn is_symlink_or_reparse_point(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink() || is_reparse_point(meta)
}

#[cfg(windows)]
fn is_reparse_point(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &fs::Metadata) -> bool {
    false
}

pub(super) fn reject_symlink(meta: &fs::Metadata, context: &str) -> io::Result<()> {
    if is_symlink_or_reparse_point(meta) {
        return Err(symlink_error(context));
    }

    Ok(())
}

pub(super) fn ensure_contained(parent: &Path, child: &Path) -> io::Result<()> {
    let canonical = fs::canonicalize(child)?;
    if !canonical.starts_with(parent) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path escapes parent directory",
        ));
    }

    Ok(())
}

pub(super) fn reject_existing_symlink(target: &Path, name: &str) -> io::Result<()> {
    match fs::symlink_metadata(target) {
        Ok(meta) => {
            reject_symlink(&meta, name)?;
            if !meta.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a regular file",
                ));
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn open_lock_file(canonical_dir: &Path) -> io::Result<File> {
    let lock_path = canonical_dir.join(DIR_LOCK_NAME);
    reject_existing_symlink(&lock_path, DIR_LOCK_NAME)?;

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;

    let meta = fs::symlink_metadata(&lock_path)?;
    reject_symlink(&meta, DIR_LOCK_NAME)?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }

    ensure_contained(canonical_dir, &lock_path)?;

    Ok(file)
}
