//! Relative opens for the read-only JSON session comparisons.
use rustix::fs::{openat, Mode, OFlags};
use std::fs::File;
use std::io;
use std::path::Path;

const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

pub(crate) fn json_directory(dir: &Path) -> io::Result<File> {
    let folder = File::from(rustix::fs::open(
        dir,
        FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?);

    match rustix::fs::statat(
        &folder,
        "sessions.sqlite",
        rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
    ) {
        Err(rustix::io::Errno::NOENT) => Ok(folder),
        Err(error) => Err(error.into()),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
    }
}

pub(crate) fn subdirectory(dir: &File, name: &str) -> io::Result<File> {
    Ok(File::from(openat(
        dir,
        name,
        FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?))
}

pub(crate) fn regular(dir: &File, name: &str) -> io::Result<File> {
    let file = File::from(openat(dir, name, FLAGS, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    Ok(file)
}
