//! Cross-platform filesystem, process, signal, and path primitives for `codeberg-d`.
//!
//! Unix keeps fd-relative `openat(..., O_NOFOLLOW)` semantics, `0700`/`0600` modes,
//! `rustix::process::test_kill_process`, and `SIGTERM` handling. Non-Unix platforms
//! (including Windows) use `symlink_metadata`, canonical containment checks, `sysinfo`
//! PID lookup, and `ctrl_c()`.

mod fs;
#[cfg(any(not(unix), test))]
pub(crate) mod non_unix;
#[cfg(any(not(unix), test))]
mod non_unix_sys;
#[cfg(test)]
mod tests;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
mod unix_sys;

#[cfg(unix)]
use unix as imp;

#[cfg(not(unix))]
use non_unix as imp;

pub use fs::{
    create_dir_private, create_private_file, ensure_dir_nofollow, ensure_subdir_nofollow,
    entry_meta_nofollow, file_version, lock_dir, metadata_version, open_dir_nofollow,
    open_file_append_nofollow, open_file_nofollow, open_file_rw_nofollow, open_regular_nofollow,
    open_root_dir, open_subdir_nofollow, read_bounded_in, read_bounded_nofollow,
    set_dir_private_mode, try_lock_dir, unlink_nofollow, write_atomic, write_atomic_path,
};

use std::error::Error;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Opaque directory handle supporting symlink-safe relative operations on Unix and non-Unix.
pub struct Dir(imp::Dir);

impl Dir {
    /// Flushes directory metadata updates to disk where supported by the OS.
    pub fn sync_all(&self) -> io::Result<()> {
        self.0.sync_all()
    }
}

/// Exclusive advisory lock guard associated with a project or session directory.
pub struct DirLock(imp::DirLock);

impl DirLock {
    /// Explicitly drops the lock guard and releases the underlying OS lock.
    pub fn release(self) {
        drop(self.0);
    }
}

/// Non-following metadata snapshot used for optimistic concurrency and safe unlinks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryMeta {
    pub is_symlink: bool,
    pub is_regular: bool,
    pub size: u64,
    pub version: String,
}

#[derive(Debug)]
struct SymlinkRefused(String);

impl fmt::Display for SymlinkRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "refusing to follow symlink at {}", self.0)
    }
}

impl Error for SymlinkRefused {}

/// Returns a structured `InvalidInput` error tagged as a symlink refusal.
pub fn symlink_error(context: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        SymlinkRefused(context.to_owned()),
    )
}

/// Returns true when `error` came from rejecting a symlink (`ELOOP` or `SymlinkRefused`).
pub fn is_symlink_error(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<SymlinkRefused>())
        || imp::is_loop_errno(error)
}

/// Reject path separators, traversal segments, empty names, and NUL bytes.
pub fn is_safe_segment(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

/// Returns whether a process with `pid` currently appears to exist.
pub fn is_pid_alive(pid: u32) -> bool {
    imp::is_pid_alive(pid)
}

/// Waits for `Ctrl-C` (and `SIGTERM` on Unix) before shutting down servers.
pub async fn wait_shutdown_signal() {
    imp::wait_shutdown_signal().await;
}

/// Resolves the current user's home directory from `HOME` (or `USERPROFILE` on non-Unix).
pub fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .or_else(|| {
            if cfg!(unix) {
                None
            } else {
                std::env::var_os("USERPROFILE").filter(|value| !value.is_empty())
            }
        })
        .map(PathBuf::from)
}

/// Percent-encodes a filesystem path for use in a SQLite `file:` URI.
pub fn encode_path_for_uri(path: &Path) -> String {
    imp::encode_path_for_uri(path)
}
