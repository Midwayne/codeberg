//! Directory listings and bounded trees.

use super::files::{nested_roots, skip_dir};
use crate::api::{Result, MISSING};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::{fs, io};

const MAX_TREE_ENTRIES: usize = 2000;

pub(super) fn list(path: &Path, label: &str) -> Result<Value> {
    if !path.is_dir() {
        return Err(MISSING.with(format!("{label} is not a directory (use read_file)")));
    }

    let mut result = Vec::new();

    for entry in sorted(path)? {
        result.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "is_dir": entry.file_type()?.is_dir(),
        }));
    }

    Ok(Value::Array(result))
}

fn sorted(path: &Path) -> io::Result<Vec<fs::DirEntry>> {
    let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());

    Ok(entries)
}

/// Lists a nested root as a directory without descending: its files belong to it.
pub(super) struct Tree<'a> {
    root: &'a Path,
    nested: Vec<PathBuf>,
    max_depth: usize,
    nodes: Vec<Value>,
}

impl<'a> Tree<'a> {
    pub(super) fn new(root: &'a Path, repos: &[super::Repo], max_depth: usize) -> Self {
        Self {
            root,
            nested: nested_roots(root, repos),
            max_depth,
            nodes: Vec::new(),
        }
    }

    pub(super) fn list(mut self, base: &Path, label: &str) -> Result<Value> {
        if !base.is_dir() {
            return Err(MISSING.with(format!("{label} is not a directory (use read_file)")));
        }

        self.visit(base, 1)?;
        Ok(Value::Array(self.nodes))
    }

    fn visit(&mut self, dir: &Path, depth: usize) -> io::Result<()> {
        for entry in sorted(dir)? {
            if self.nodes.len() >= MAX_TREE_ENTRIES {
                return Ok(());
            }

            let kind = entry.file_type()?;
            let path = entry.path();

            if kind.is_dir() && skip_dir(&entry.file_name()) {
                continue;
            }

            self.nodes.push(json!({
                "path": super::posix_path(path.strip_prefix(self.root).unwrap_or(&path)),
                "depth": depth,
                "is_dir": kind.is_dir(),
            }));

            let nested = self.nested.contains(&path);
            if kind.is_dir() && depth < self.max_depth && !nested {
                self.visit(&path, depth + 1)?;
            }
        }

        Ok(())
    }
}
