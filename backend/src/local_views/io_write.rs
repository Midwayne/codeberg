use crate::platform;
use std::io;
use std::path::Path;
use time::OffsetDateTime;

/// Atomically write a private (`0600` on Unix) file inside a `0700` directory, rejecting symlinks.
pub fn write_bytes_atomic(dir: &Path, filename: &str, bytes: &[u8]) -> io::Result<()> {
    let dir_handle = platform::ensure_dir_nofollow(dir)?;
    platform::write_atomic(&dir_handle, dir, filename, bytes)?;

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
