use crate::api::{Result, FORBIDDEN, INVALID};
use crate::workspace::Repo;
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

pub(super) const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;

pub fn walk(root: &Path, repos: &[Repo], depth: Option<usize>) -> ignore::Walk {
    let nested: Vec<_> = repos
        .iter()
        .filter(|r| r.root != root && r.root.starts_with(root))
        .map(|r| r.root.clone())
        .collect();

    ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .max_depth(depth)
        .sort_by_file_path(Path::cmp)
        .filter_entry(move |e| {
            e.depth() == 0
                || (!e.path_is_symlink()
                    && !nested.iter().any(|p| p == e.path())
                    && !include_str!("../../../configs/walk_skip_dirs.txt")
                        .lines()
                        .any(|name| e.file_name() == name))
        })
        .build()
}

pub(super) fn resolve(root: &Path, path: &str) -> Result<PathBuf> {
    if Path::new(path)
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(FORBIDDEN);
    }

    let full = root.join(path).canonicalize()?;
    if !full.starts_with(root) {
        return Err(FORBIDDEN);
    }

    Ok(full)
}

pub fn read(path: &Path) -> Result<String> {
    if !path.is_file() {
        return Err(INVALID);
    }

    let mut data = String::new();
    fs::File::open(path)?
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_string(&mut data)?;

    if data.len() > MAX_FILE_BYTES {
        return Err(INVALID);
    }

    Ok(data)
}
