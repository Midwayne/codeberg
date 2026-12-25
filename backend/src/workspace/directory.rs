use super::{walk, Repo};
use crate::api::{Error, Result, INVALID};
use serde_json::{json, Value};
use std::{fs, path::Path};

pub(super) fn list(path: &Path) -> Result<Value> {
    let mut entries = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());

    let mut result = Vec::new();

    for entry in entries {
        result.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "is_dir": entry.file_type()?.is_dir(),
        }));
    }

    Ok(Value::Array(result))
}

pub(super) fn tree(path: &Path, repo: &Repo, repos: &[Repo], depth: usize) -> Result<Value> {
    if !path.is_dir() {
        return Err(INVALID);
    }

    let mut result = Vec::new();

    for entry in walk(path, repos, Some(depth)).skip(1).take(2000) {
        let entry = entry.map_err(|_| Error(500, "IO_ERROR"))?;
        let relative = entry.path().strip_prefix(&repo.root).map_err(|_| INVALID)?;

        result.push(json!({
            "path": relative,
            "depth": entry.depth(),
            "is_dir": entry.path().is_dir(),
        }));
    }

    Ok(Value::Array(result))
}
