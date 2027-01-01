//! Atomic, symlink-safe JSON storage, ETag computation, and ISO-8601 timestamps.

mod io;

use self::io::{open_canvas_file_nofollow, prepare_dir_nofollow};
use super::error::{CanvasError, CanvasResult};
use super::types::{validate_safe_segment, Scene};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self as std_io, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tempfile::NamedTempFile;
use time::OffsetDateTime;

pub use super::storage_lock::{acquire_lock, with_canvas_lock, LockGuard};

/// Default maximum JSON document size for canvas settings and index metadata (1 MiB).
pub const DEFAULT_JSON_LIMIT: u64 = 1024 * 1024;

/// Read a bounded JSON file under `root` without following symlinks, returning `Ok(None)` if absent.
pub fn read_json_bounded<T: DeserializeOwned>(
    root: &Path,
    filename: &str,
    max_bytes: u64,
) -> CanvasResult<Option<T>> {
    if !validate_safe_segment(filename) {
        return Err(CanvasError::InvalidRequest(
            "Invalid canvas filename.".to_owned(),
        ));
    }

    let Some(file) = open_canvas_file_nofollow(root, filename)? else {
        return Ok(None);
    };

    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot read canvas data: {err}")))?;

    if bytes.len() as u64 > max_bytes {
        return Err(CanvasError::Unavailable(
            "Cannot read canvas data: file exceeds size limit.".to_owned(),
        ));
    }

    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| CanvasError::Unavailable("Cannot read canvas data: invalid JSON.".to_owned()))
}

/// Atomically write a private (`0600` on Unix) JSON file inside a `0700` directory, rejecting symlinks.
pub fn write_json_atomic<T: Serialize>(dir: &Path, filename: &str, value: &T) -> CanvasResult<()> {
    if !validate_safe_segment(filename) {
        return Err(CanvasError::InvalidRequest(
            "Invalid target filename.".to_owned(),
        ));
    }

    let bytes = serde_json::to_vec(value)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot encode canvas JSON: {err}")))?;

    write_bytes_atomic(dir, filename, &bytes)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot save canvas: {err}")))
}

fn write_bytes_atomic(dir: &Path, filename: &str, bytes: &[u8]) -> std_io::Result<()> {
    let dir_handle = prepare_dir_nofollow(dir)?;
    let target = dir.join(filename);

    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            return Err(std_io::Error::new(
                std_io::ErrorKind::InvalidInput,
                "refusing to overwrite symlink",
            ));
        }
    }

    let mut temp = NamedTempFile::new_in(dir)?;

    #[cfg(unix)]
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;

    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;

    temp.persist(&target).map_err(|err| err.error)?;

    if let Some(handle) = dir_handle {
        handle.sync_all()?;
    }

    Ok(())
}

/// Compute opaque SHA-256 base64url ETag matching `backend/src/local_views/canvas/lock.rs`.
pub fn compute_etag(root: &Path, scene: &Scene) -> String {
    let identity = serde_json::to_string(&(
        root.to_string_lossy(),
        scene.name.as_str(),
        scene.revision,
        scene.updated_at.as_str(),
    ))
    .unwrap_or_default();

    let digest = Sha256::digest(identity.as_bytes());
    format!("\"{}\"", URL_SAFE_NO_PAD.encode(digest))
}

/// Format current UTC time as ISO-8601 milliseconds (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
pub fn now_iso8601() -> String {
    let now = OffsetDateTime::now_utc();
    let date = now.date();
    let time = now.time();

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        date.year(),
        u8::from(date.month()),
        date.day(),
        time.hour(),
        time.minute(),
        time.second(),
        time.millisecond()
    )
}
