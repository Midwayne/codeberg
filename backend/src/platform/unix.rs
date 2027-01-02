//! Unix implementation using fd-relative `rustix` `openat(..., O_NOFOLLOW)`.

pub(super) use super::unix_sys::{
    create_dir_private, create_private_file, encode_path_for_uri, is_loop_errno, is_pid_alive,
    lock_dir, metadata_version, set_dir_private_mode, try_lock_dir, wait_shutdown_signal,
};

use super::{symlink_error, EntryMeta};
use rustix::fs::{mkdirat, openat, renameat, statat, unlinkat, AtFlags, FileType, Mode, OFlags};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::DIRECTORY);

const TEMP_CREATE_FLAGS: OFlags = OFlags::WRONLY
    .union(OFlags::CREATE)
    .union(OFlags::EXCL)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) struct Dir(pub(super) File);

impl Dir {
    pub(super) fn sync_all(&self) -> io::Result<()> {
        self.0.sync_all()
    }
}

pub(super) struct DirLock(pub(super) File);

impl Drop for DirLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(super) fn open_root_dir(path: &Path) -> io::Result<Dir> {
    File::open(path).map(Dir)
}

pub(super) fn open_dir_nofollow(path: &Path) -> io::Result<Dir> {
    rustix::fs::open(path, DIR_FLAGS, Mode::empty())
        .map(File::from)
        .map(Dir)
        .map_err(io::Error::from)
}

pub(super) fn ensure_dir_nofollow(path: &Path) -> io::Result<Dir> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(symlink_error(&path.display().to_string()));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "path is not a directory",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => create_dir_private(path)?,
        Err(error) => return Err(error),
    }

    open_dir_nofollow(path)
}

pub(super) fn open_subdir_nofollow(parent: &Dir, name: &str) -> io::Result<Dir> {
    match openat(&parent.0, name, DIR_FLAGS, Mode::empty()) {
        Ok(fd) => Ok(Dir(File::from(fd))),
        Err(rustix::io::Errno::NOTDIR)
            if matches!(
                statat(&parent.0, name, AtFlags::SYMLINK_NOFOLLOW),
                Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::Symlink
            ) =>
        {
            Err(symlink_error(name))
        }
        Err(error) => Err(io::Error::from(error)),
    }
}

pub(super) fn ensure_subdir_nofollow(parent: &Dir, name: &str) -> io::Result<Dir> {
    match mkdirat(&parent.0, name, Mode::from_raw_mode(0o700)) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => {}
        Err(errno) => return Err(io::Error::from(errno)),
    }

    open_subdir_nofollow(parent, name)
}

pub(super) fn open_file_nofollow(path: &Path) -> io::Result<File> {
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;

    OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
}

pub(super) fn open_regular_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    openat(&parent.0, name, READ_FLAGS, Mode::empty())
        .map(File::from)
        .map_err(io::Error::from)
}

pub(super) fn open_file_append_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    let flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::APPEND | OFlags::CLOEXEC | OFlags::NOFOLLOW;

    openat(&parent.0, name, flags, Mode::from_raw_mode(0o600))
        .map(File::from)
        .map_err(io::Error::from)
}

pub(super) fn open_file_rw_nofollow(parent: &Dir, name: &str) -> io::Result<File> {
    let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW;

    openat(&parent.0, name, flags, Mode::empty())
        .map(File::from)
        .map_err(io::Error::from)
}

pub(super) fn entry_meta_nofollow(parent: &Dir, name: &str) -> io::Result<Option<EntryMeta>> {
    let stat = match statat(&parent.0, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(errno) => return Err(io::Error::from(errno)),
    };

    let kind = FileType::from_raw_mode(stat.st_mode);
    let nanos = i128::from(stat.st_mtime) * 1_000_000_000 + i128::from(stat.st_mtime_nsec);

    Ok(Some(EntryMeta {
        is_symlink: kind == FileType::Symlink,
        is_regular: kind == FileType::RegularFile,
        size: stat.st_size as u64,
        version: format!("{}:{}:{nanos}", stat.st_ino, stat.st_size),
    }))
}

pub(super) fn unlink_nofollow(parent: &Dir, name: &str) -> io::Result<Option<EntryMeta>> {
    let Some(meta) = entry_meta_nofollow(parent, name)? else {
        return Ok(None);
    };

    if meta.is_symlink {
        return Err(symlink_error(name));
    }

    match unlinkat(&parent.0, name, AtFlags::empty()) {
        Ok(()) => {
            let _ = parent.0.sync_all();
            Ok(Some(meta))
        }
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(errno) => Err(io::Error::from(errno)),
    }
}

pub(super) fn write_atomic(
    dir: &Dir,
    _dir_path: &Path,
    filename: &str,
    bytes: &[u8],
) -> io::Result<String> {
    if let Some(meta) = entry_meta_nofollow(dir, filename)? {
        if meta.is_symlink {
            return Err(symlink_error(filename));
        }

        if !meta.is_regular {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a regular file",
            ));
        }
    }

    let (mut temp_file, temp_name) = create_temp_in_dir(dir)?;
    let mut cleanup = TempUnlinkGuard {
        dir: &dir.0,
        name: &temp_name,
        armed: true,
    };

    temp_file.set_permissions(fs::Permissions::from_mode(0o600))?;
    temp_file.write_all(bytes)?;
    temp_file.sync_all()?;

    let version = metadata_version(&temp_file.metadata()?);
    drop(temp_file);

    renameat(&dir.0, &temp_name, &dir.0, filename).map_err(io::Error::from)?;
    cleanup.armed = false;
    dir.sync_all()?;

    Ok(version)
}

fn create_temp_in_dir(dir: &Dir) -> io::Result<(File, String)> {
    let pid = std::process::id();

    for _ in 0..64 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!(".codeberg-tmp-{pid}-{seq}");

        match openat(&dir.0, &name, TEMP_CREATE_FLAGS, Mode::from_raw_mode(0o600)) {
            Ok(fd) => return Ok((File::from(fd), name)),
            Err(rustix::io::Errno::EXIST) => continue,
            Err(errno) => return Err(io::Error::from(errno)),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate unique temporary file",
    ))
}

struct TempUnlinkGuard<'a> {
    dir: &'a File,
    name: &'a str,
    armed: bool,
}

impl Drop for TempUnlinkGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = unlinkat(self.dir, self.name, AtFlags::empty());
        }
    }
}
