use super::super::{LocalViewError, LocalViewResult};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const LOCK_TIMEOUT: Duration = Duration::from_secs(1);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(20);
const LOCK_STALE_AGE: Duration = Duration::from_secs(10);

pub(super) struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Cross-process PID lock file matching `agent/src/core/fs-lock.ts`.
pub(super) fn acquire_lock(path: &Path) -> LocalViewResult<LockGuard> {
    let deadline = Instant::now() + LOCK_TIMEOUT;

    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(mut file) => {
                let _ = write!(file, "{}", std::process::id());
                return Ok(LockGuard(path.to_path_buf()));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if lock_is_abandoned(path) {
                    let _ = fs::remove_file(path);
                    continue;
                }

                if Instant::now() >= deadline {
                    return Err(LocalViewError::unavailable(
                        "Canvas is busy. Retry in a moment.",
                    ));
                }

                thread::sleep(LOCK_POLL_INTERVAL);
            }
            Err(error) => {
                return Err(LocalViewError::unavailable(format!(
                    "Cannot lock canvas: {error}"
                )));
            }
        }
    }
}

fn lock_is_abandoned(path: &Path) -> bool {
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(pid) = text.trim().parse::<i32>() {
            if pid > 0 {
                if let Some(pid) = rustix::process::Pid::from_raw(pid) {
                    return rustix::process::test_kill_process(pid) == Err(rustix::io::Errno::SRCH);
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

/// Compute opaque SHA-256 base64url ETag matching `agent/src/web/canvas/routes.ts`.
pub(super) fn compute_etag(root: &Path, scene: &Value) -> String {
    let identity = serde_json::to_string(&(
        root.to_string_lossy(),
        scene["name"].as_str().unwrap_or(""),
        scene["revision"].as_u64().unwrap_or(0),
        scene["updatedAt"].as_str().unwrap_or(""),
    ))
    .unwrap_or_default();

    let digest = Sha256::digest(identity.as_bytes());
    format!("\"{}\"", base64url_no_pad(&digest))
}

fn base64url_no_pad(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));

    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);

        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        }
    }

    out
}
