//! Unix permissions, locking, PID liveness, shutdown signals, and URI encoding.

use super::unix::{open_dir_nofollow, Dir, DirLock};
use percent_encoding::{percent_encode, AsciiSet, NON_ALPHANUMERIC};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use tokio::signal::unix::{signal, SignalKind};

const URI_SAFE: AsciiSet = NON_ALPHANUMERIC.remove(b'/').remove(b'.');

pub(super) fn is_loop_errno(error: &io::Error) -> bool {
    error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error())
}

pub(super) fn create_dir_private(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

pub(super) fn set_dir_private_mode(path: &Path) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

pub(super) fn create_private_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

pub(super) fn metadata_version(meta: &fs::Metadata) -> String {
    let nanos = i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec());
    format!("{}:{}:{nanos}", meta.ino(), meta.size())
}

pub(super) fn try_lock_dir(path: &Path) -> io::Result<(Dir, DirLock)> {
    let dir = open_dir_nofollow(path)?;
    let lock_file = dir.0.try_clone()?;
    lock_file.try_lock()?;

    Ok((dir, DirLock(lock_file)))
}

pub(super) fn lock_dir(path: &Path) -> io::Result<(Dir, DirLock)> {
    let dir = open_dir_nofollow(path)?;
    let lock_file = dir.0.try_clone()?;
    lock_file.lock()?;

    Ok((dir, DirLock(lock_file)))
}

pub(super) fn is_pid_alive(pid: u32) -> bool {
    let Ok(raw) = i32::try_from(pid) else {
        return false;
    };

    if raw <= 0 {
        return false;
    }

    rustix::process::Pid::from_raw(raw).is_some_and(|target| {
        rustix::process::test_kill_process(target) != Err(rustix::io::Errno::SRCH)
    })
}

pub(super) async fn wait_shutdown_signal() {
    let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");

    tokio::select! {
        _ = term.recv() => {},
        _ = tokio::signal::ctrl_c() => {},
    }
}

pub(super) fn encode_path_for_uri(path: &Path) -> String {
    percent_encode(path.as_os_str().as_bytes(), &URI_SAFE).to_string()
}
