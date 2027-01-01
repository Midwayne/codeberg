//! Cross-process PID lock file matching `backend/src/local_views/canvas/lock.rs`.

use super::error::{CanvasError, CanvasResult};
#[cfg(unix)]
use rustix::fs::{Mode, OFlags};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const LOCK_TIMEOUT: Duration = Duration::from_secs(1);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(20);
const LOCK_STALE_AGE: Duration = Duration::from_secs(10);

/// RAII guard releasing `.write-lock` on drop.
pub struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Acquire `<root>/.write-lock` matching `backend/src/local_views/canvas/lock.rs`.
pub fn with_canvas_lock<T>(
    root: &Path,
    action: impl FnOnce() -> CanvasResult<T>,
) -> CanvasResult<T> {
    reject_symlink_root(root)?;

    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);

    #[cfg(unix)]
    builder.mode(0o700);

    builder
        .create(root)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot prepare canvas: {err}")))?;

    verify_real_directory(root)?;

    let _guard = acquire_lock(&root.join(".write-lock"))?;
    action()
}

fn reject_symlink_root(root: &Path) -> CanvasResult<()> {
    match fs::symlink_metadata(root) {
        Ok(meta) => check_directory_metadata(&meta),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(CanvasError::Unavailable(format!(
            "Cannot prepare canvas: {err}"
        ))),
    }
}

fn verify_real_directory(root: &Path) -> CanvasResult<()> {
    let meta = fs::symlink_metadata(root)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot prepare canvas: {err}")))?;
    check_directory_metadata(&meta)?;

    #[cfg(unix)]
    {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::DIRECTORY;
        rustix::fs::open(root, flags, Mode::empty()).map_err(|err| {
            CanvasError::Unavailable(format!("Refusing unsafe canvas directory: {err}"))
        })?;
    }

    Ok(())
}

fn check_directory_metadata(meta: &fs::Metadata) -> CanvasResult<()> {
    let is_symlink = meta.file_type().is_symlink();

    #[cfg(windows)]
    let is_reparse = (meta.file_attributes() & 0x0400) != 0;
    #[cfg(not(windows))]
    let is_reparse = false;

    if is_symlink || is_reparse || !meta.is_dir() {
        return Err(CanvasError::Unavailable(
            "Refusing to lock canvas through a symlink or non-directory root.".to_owned(),
        ));
    }

    Ok(())
}

/// Acquire an exclusive PID lock file with abandoned-lock recovery.
pub fn acquire_lock(path: &Path) -> CanvasResult<LockGuard> {
    let deadline = Instant::now() + LOCK_TIMEOUT;

    loop {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);

        #[cfg(unix)]
        options.mode(0o600);

        match options.open(path) {
            Ok(mut file) => {
                let _ = write!(file, "{}", std::process::id());
                return Ok(LockGuard(path.to_path_buf()));
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                if lock_is_abandoned(path) {
                    let _ = fs::remove_file(path);
                    continue;
                }

                if Instant::now() >= deadline {
                    return Err(CanvasError::Unavailable(
                        "Canvas is busy. Retry in a moment.".to_owned(),
                    ));
                }

                thread::sleep(LOCK_POLL_INTERVAL);
            }
            Err(err) => {
                return Err(CanvasError::Unavailable(format!(
                    "Cannot lock canvas: {err}"
                )));
            }
        }
    }
}

fn lock_is_abandoned(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };

    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }

    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(raw_pid) = text.trim().parse::<i32>() {
            if raw_pid > 0 {
                if let Some(abandoned) = pid_is_gone(raw_pid) {
                    return abandoned;
                }
            }
        }
    }

    meta.modified()
        .ok()
        .and_then(|mtime| mtime.elapsed().ok())
        .is_some_and(|age| age > LOCK_STALE_AGE)
}

#[cfg(unix)]
fn pid_is_gone(raw_pid: i32) -> Option<bool> {
    let pid = rustix::process::Pid::from_raw(raw_pid)?;
    Some(rustix::process::test_kill_process(pid) == Err(rustix::io::Errno::SRCH))
}

#[cfg(not(unix))]
fn pid_is_gone(raw_pid: i32) -> Option<bool> {
    if raw_pid as u32 == std::process::id() {
        return Some(false);
    }

    // Fall back to stale-age recovery without pulling OS-specific process APIs into codeberg-agent.
    None
}
