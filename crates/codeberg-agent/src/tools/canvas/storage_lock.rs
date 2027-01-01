//! Cross-process PID lock file matching `backend/src/local_views/canvas/lock.rs`.

use super::error::{CanvasError, CanvasResult};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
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
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);

    #[cfg(unix)]
    builder.mode(0o700);

    builder
        .create(root)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot prepare canvas: {err}")))?;

    let _guard = acquire_lock(&root.join(".write-lock"))?;
    action()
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
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(raw_pid) = text.trim().parse::<i32>() {
            if raw_pid > 0 {
                if let Some(abandoned) = pid_is_gone(raw_pid) {
                    return abandoned;
                }
            }
        }
    }

    fs::metadata(path)
        .and_then(|meta| meta.modified())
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
