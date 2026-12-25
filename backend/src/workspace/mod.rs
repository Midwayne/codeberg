//! Repository roots, safe file access, and tools that work before indexing.

mod directory;
mod files;
mod git;
mod pipeline;
pub(crate) mod pull;
mod read_file;
mod scan;

use crate::api::{number, string, Result, MISSING};
use files::resolve;
pub(crate) use files::{read, walk};
pub(crate) use scan::path_filter;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;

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

pub fn run(repos: &[Repo], name: &str, args: &Value) -> Result<Value> {
    let repo = match (string(args, "repo"), repos) {
        ("" | "root", [r]) => r,
        ("" | "root", _) => return Err(MISSING),
        (key, _) => repos.iter().find(|r| r.key == key).ok_or(MISSING)?,
    };

    let rel = string(args, "path");
    let path = resolve(&repo.root, rel)?;

    match name {
        "pipe" => pipeline::run(repo, args),
        "sed" => pipeline::sed(&read(&path)?, args),
        "grep" | "glob" => scan::run(repos, repo, name, args),
        "read_file" => read_file::read(&path, args),
        "list_dir" => directory::list(&path),
        "tree" => directory::tree(&path, repo, repos, number(args, "max_depth", 3)),
        "git_log" | "git_blame" => git::run(repo, name, args),
        _ => text(&read(&path)?, name, args),
    }
}

fn text(data: &str, name: &str, args: &Value) -> Result<Value> {
    let lines: Vec<_> = data.split_terminator('\n').collect();
    let n = number(args, "lines", 20).min(lines.len());

    match name {
        "wc" => Ok(json!({
            "bytes": data.len(),
            "words": data.split_whitespace().count(),
            "lines": lines.len(),
        })),
        "head" | "tail" => {
            let from = if name == "head" { 0 } else { lines.len() - n };

            Ok(json!({
                "content": lines[from..from + n].join("\n"),
                "lines": n,
            }))
        }
        _ => Err(MISSING),
    }
}
