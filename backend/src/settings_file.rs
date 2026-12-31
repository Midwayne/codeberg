use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use tempfile::NamedTempFile;

pub const LIMIT: u64 = 1024 * 1024;

// Bound reads even if a file grows after opening. Node retains ownership
// of oversized files, links, non-regular entries and filesystem errors.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }

    Ok(Some(bytes))
}

pub enum Destination {
    Models,
    Tools,
}

impl Destination {
    /// The caller serializes writers through the check and rename. A false
    /// result leaves the previous file in place. Directory sync can fail
    /// after publication, so reconcile an I/O error before retrying.
    pub fn publish_if(
        self,
        home: &Path,
        document: &[u8],
        matches: impl FnOnce(Option<&[u8]>) -> bool,
    ) -> io::Result<bool> {
        let name = match self {
            Self::Models => "model-settings.json",
            Self::Tools => "tool-settings.json",
        };
        let path = home.join(name);

        let mut temp = NamedTempFile::new_in(home)?;
        temp.write_all(document)?;
        temp.as_file().sync_all()?;

        if !matches(read(&path)?.as_deref()) {
            return Ok(false);
        }

        temp.persist(path).map_err(|error| error.error)?;
        File::open(home)?.sync_all()?;
        Ok(true)
    }
}
