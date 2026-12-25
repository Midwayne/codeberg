//! Build the next snapshot from live sources, a saved index, and fresh parses.
//! A path-scoped change revisits only those paths; anything else walks every root.

mod scan;

use super::{graph_enabled, snapshot::Saved, watch::Changes, Index};
use crate::workspace::{self, Repo};
use scan::Scan;
use std::io;
use std::path::Path;

impl Index {
    /// Parse, embed and publish in one step, for exports and tests.
    pub fn refresh(&self, repos: &[Repo]) -> io::Result<Self> {
        let mut next = self.scan(repos, &Changes::everything())?;
        next.embed()?;
        next.publish_vectors(self, &super::vectors::Namespace::new(None, repos))?;

        Ok(next)
    }

    /// Parse changed sources into a new snapshot that still serves the previous
    /// vectors. Embedding and vector publication happen afterwards.
    pub(super) fn scan(&self, repos: &[Repo], changes: &Changes) -> io::Result<Self> {
        Ok(self.scan_with(repos, changes, Saved::default())?.0)
    }

    /// Like `scan`, restoring unchanged files from `saved`. Also reports
    /// whether the set of sources or any parse changed.
    pub(super) fn scan_with(
        &self,
        repos: &[Repo],
        changes: &Changes,
        saved: Saved,
    ) -> io::Result<(Self, bool)> {
        let previous_count = self.files.len() + saved.files.len();
        let mut scan = Scan::new(self, changes, saved, graph_enabled());

        if changes.everything_changed() {
            scan.walk_all(repos)?;
        } else {
            scan.walk_changed(repos)?;
        }

        let changed = scan.parsed_any || previous_count != scan.next.files.len();
        Ok((scan.next, changed))
    }
}

/// `CBERG_MAX_FILE_BYTES` caps indexed files; 0 disables the cap.
fn max_file_bytes() -> u64 {
    crate::settings::number("CBERG_MAX_FILE_BYTES", 1_048_576)
}

/// The innermost configured root holding `path`, and the path relative to it.
fn owner<'r, 'p>(repos: &'r [Repo], path: &'p Path) -> Option<(&'r Repo, &'p Path)> {
    repos
        .iter()
        .filter(|repo| path.starts_with(&repo.root))
        .max_by_key(|repo| repo.root.as_os_str().len())
        .map(|repo| (repo, path.strip_prefix(&repo.root).unwrap_or(path)))
}

/// Indexing never descends skip-listed directories such as `.git` or `node_modules`.
pub(super) fn ignored(repos: &[Repo], path: &Path) -> bool {
    owner(repos, path).is_none_or(|(_, relative)| {
        relative
            .parent()
            .is_some_and(|dirs| dirs.iter().any(workspace::skip_dir))
            || (path.is_dir() && relative.file_name().is_some_and(workspace::skip_dir))
    })
}

#[cfg(test)]
mod tests;
