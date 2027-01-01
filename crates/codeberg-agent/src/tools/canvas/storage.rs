//! Atomic, symlink-safe JSON storage, ETag computation, and ISO-8601 timestamps.

use super::error::{CanvasError, CanvasResult};
use super::types::{validate_safe_segment, Scene};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rustix::fs::{openat, Mode, OFlags};
use serde::de::DeserializeOwned;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use tempfile::NamedTempFile;
use time::OffsetDateTime;

pub use super::storage_lock::{acquire_lock, with_canvas_lock, LockGuard};

/// Default maximum JSON document size for canvas settings and index metadata (1 MiB).
pub const DEFAULT_JSON_LIMIT: u64 = 1024 * 1024;

const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

/// Read a bounded JSON file under `root` using `O_NOFOLLOW`, returning `Ok(None)` if absent.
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

    let is_regular = file
        .metadata()
        .map(|meta| meta.is_file())
        .map_err(|err| CanvasError::Unavailable(format!("Cannot read canvas data: {err}")))?;

    if !is_regular {
        return Err(CanvasError::Unavailable(
            "Cannot read canvas data: expected a regular file.".to_owned(),
        ));
    }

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

/// Atomically write a private (`0600`) JSON file inside a `0700` directory, rejecting symlinks.
pub fn write_json_atomic<T: Serialize>(dir: &Path, filename: &str, value: &T) -> CanvasResult<()> {
    if !validate_safe_segment(filename) {
        return Err(CanvasError::InvalidRequest(
            "Invalid target filename.".to_owned(),
        ));
    }

    let bytes = serde_json::to_vec(value)
        .map_err(|err| CanvasError::Unavailable(format!("Cannot encode canvas JSON: {err}")))?;

    let write_res = (|| -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;

        let dir_handle = File::from(rustix::fs::open(
            dir,
            READ_FLAGS | OFlags::DIRECTORY,
            Mode::empty(),
        )?);

        let target = dir.join(filename);

        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "refusing to overwrite symlink",
                ));
            }
        }

        let mut temp = NamedTempFile::new_in(dir)?;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;

        temp.persist(&target).map_err(|err| err.error)?;
        dir_handle.sync_all()?;

        Ok(())
    })();

    write_res.map_err(|err| CanvasError::Unavailable(format!("Cannot save canvas: {err}")))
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
