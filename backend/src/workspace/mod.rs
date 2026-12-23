//! Repository roots, safe file access, and tools that work before indexing.
mod files;
mod git;
mod pipeline;
pub(crate) mod pull;
mod read_file;
mod scan;

use crate::api::{number, string, Error, Result, INVALID, MISSING};
use files::resolve;
pub(crate) use files::{read, walk};
pub(crate) use scan::path_filter;
use serde::Serialize;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

#[derive(Serialize, Clone, serde::Deserialize)]
pub(crate) struct Repo {
    pub(crate) key: String,
    pub(crate) root: PathBuf,
}

pub(crate) fn parse_roots(config: &str) -> std::io::Result<Vec<Repo>> {
    let mut repos: Vec<Repo> = vec![];
    for line in config.lines().filter(|s| !s.is_empty()) {
        let (key, path) = line
            .split_once('\t')
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        let root = std::fs::canonicalize(path)?;
        if key.is_empty() || !root.is_dir() || repos.iter().any(|r| r.key == key || r.root == root)
        {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        repos.push(Repo {
            key: key.into(),
            root,
        });
    }

    Ok(repos)
}

pub fn run(repos: &[Repo], name: &str, a: &Value) -> Result<Value> {
    let repo = match (string(a, "repo"), repos) {
        ("" | "root", [r]) => r,
        ("" | "root", _) => return Err(MISSING),
        (key, _) => repos.iter().find(|r| r.key == key).ok_or(MISSING)?,
    };
    let rel = string(a, "path");
    let path = resolve(&repo.root, rel)?;
    match name {
        "pipe" => pipeline::run(repo, a),
        "sed" => pipeline::sed(&read(&path)?, a),
        "grep" | "glob" => scan::run(repos, repo, name, a),
        "read_file" => read_file::read(&path, a),
        "list_dir" => {
            let mut entries = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
            entries.sort_by_key(|e| e.file_name());
            let mut result = vec![];
            for e in entries {
                result.push(json!({"name":e.file_name().to_string_lossy(),"is_dir":e.file_type()?.is_dir()}));
            }
            Ok(Value::Array(result))
        }
        "tree" => {
            if !path.is_dir() {
                return Err(INVALID);
            }
            let mut result = vec![];
            let depth = number(a, "max_depth", 3);
            for entry in walk(&path, repos, Some(depth)).skip(1).take(2000) {
                let e = entry.map_err(|_| Error(500, "IO_ERROR"))?;
                result.push(json!({
                "path":e.path().strip_prefix(&repo.root).unwrap(),
                "depth":e.depth(),
                "is_dir":e.path().is_dir()
                }));
            }
            Ok(Value::Array(result))
        }
        "git_log" | "git_blame" => git::run(repo, name, a),
        _ => text(&read(&path)?, name, a),
    }
}

fn text(data: &str, name: &str, a: &Value) -> Result<Value> {
    let lines: Vec<_> = data.split_terminator('\n').collect();
    let n = number(a, "lines", 20).min(lines.len());
    match name {
        "wc" => Ok(
            json!({"bytes":data.len(),"words":data.split_whitespace().count(),"lines":lines.len()}),
        ),
        "head" | "tail" => {
            let from = if name == "head" { 0 } else { lines.len() - n };
            Ok(json!({"content":lines[from..from+n].join("\n"),"lines":n}))
        }
        _ => Err(MISSING),
    }
}
