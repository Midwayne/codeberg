use crate::platform::{open_dir_nofollow, read_bounded_nofollow};
use std::io::{self, Write};
use std::path::Path;
use tempfile::NamedTempFile;

pub const LIMIT: u64 = 1024 * 1024;

// Bound reads even if a file grows after opening. Node retains ownership
// of oversized files, links, non-regular entries and filesystem errors.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    read_bounded_nofollow(path, LIMIT)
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
        open_dir_nofollow(home)?.sync_all()?;
        Ok(true)
    }
}
