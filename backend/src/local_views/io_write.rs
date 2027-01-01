use super::io::{open_dir_nofollow, validate_safe_segment};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use tempfile::NamedTempFile;
use time::OffsetDateTime;

/// Atomically write a private (`0600`) file inside a `0700` directory, rejecting symlinks.
pub fn write_bytes_atomic(dir: &Path, filename: &str, bytes: &[u8]) -> io::Result<()> {
    if !validate_safe_segment(filename) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid target filename",
        ));
    }

    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;

    let dir_handle = open_dir_nofollow(dir)?;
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
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;

    temp.persist(&target).map_err(|error| error.error)?;
    dir_handle.sync_all()?;

    Ok(())
}

/// Format current UTC time as an ISO-8601 millisecond timestamp (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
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
