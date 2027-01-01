//! Repository roots, safe file access, and tools that work before indexing.

mod child;
pub(crate) mod citations;
mod directory;
mod files;
mod git;
mod grep;
mod paths;
mod pipeline;
pub(crate) mod pull;
mod read_file;
mod scan;

use crate::api::{number, string, Result, MISSING};
pub(crate) use files::{binary, decode, read, skip_dir, walk, Walk};
pub(crate) use git::git;
pub(crate) use grep::{preview, search_roots as grep_owned};
pub(crate) use paths::posix_path;
pub(crate) use scan::PathFilter;
use serde::Serialize;
use serde_json::{json, Value};
use std::io;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

#[derive(Serialize, Clone, serde::Deserialize)]
pub(crate) struct Repo {
    pub(crate) key: String,
    pub(crate) root: PathBuf,
}

/// Parse `key<TAB>path` lines. A missing root is skipped so one unmounted
/// directory cannot keep the others from starting.
pub(crate) fn parse_roots(config: &str) -> std::io::Result<Vec<Repo>> {
    let mut repos: Vec<Repo> = vec![];

    for line in config.lines().filter(|s| !s.is_empty()) {
        let (key, path) = line
            .split_once('\t')
            .ok_or(std::io::ErrorKind::InvalidInput)?;

        let Some(root) = std::fs::canonicalize(path).ok().filter(|p| p.is_dir()) else {
            eprintln!("Skipping repository {key:?}: missing root {path:?}");
            continue;
        };

        add_root(
            &mut repos,
            Repo {
                key: key.into(),
                root,
            },
        )?;
    }

    Ok(repos)
}

fn add_root(repos: &mut Vec<Repo>, repo: Repo) -> io::Result<()> {
    if repo.key.is_empty()
        || repos
            .iter()
            .any(|r| r.key == repo.key || r.root == repo.root)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    repos.push(repo);
    Ok(())
}

/// Catalog paths are already resolved at project creation. Do not follow
/// a replacement link into a different project when taking a fresh snapshot.
pub(crate) fn citation_roots(
    roots: Vec<Repo>,
    cancel: &CancellationToken,
) -> io::Result<Vec<Repo>> {
    let mut repos = Vec::new();

    for repo in roots {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }

        let root = match repo.root.canonicalize() {
            Ok(path) => path,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };

        if root != repo.root {
            return Err(io::ErrorKind::Unsupported.into());
        }

        if root.metadata()?.is_dir() {
            add_root(&mut repos, repo)?;
        }
    }

    Ok(repos)
}

/// The repository a tool names. `""` and `root` mean the only configured root.
pub(crate) fn select<'a>(repos: &'a [Repo], key: &str) -> Result<&'a Repo> {
    let available = || {
        repos
            .iter()
            .map(|repo| repo.key.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };

    match (key, repos) {
        ("" | "root", [only]) => Ok(only),
        ("" | "root", _) => {
            Err(MISSING.with(format!("repo required (available: {})", available())))
        }
        (key, _) => repos.iter().find(|r| r.key == key).ok_or_else(|| {
            MISSING.with(format!("unknown repo {key:?} (available: {})", available()))
        }),
    }
}

/// Each selected root contributes only its own files. An explicit parent
/// includes all configured descendants, even below ignored directories.
pub(crate) fn search_roots<'a>(repos: &'a [Repo], key: &str) -> Result<Vec<&'a Repo>> {
    if key.is_empty() {
        return Ok(repos.iter().collect());
    }

    let parent = select(repos, key)?;
    Ok(repos
        .iter()
        .filter(|repo| repo.root.starts_with(&parent.root))
        .collect())
}

pub fn run(
    repos: &[Repo],
    name: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value> {
    if name == "grep" {
        return grep::run(repos, args);
    }

    let repo = select(repos, string(args, "repo"))?;
    let label = string(args, "path");
    let path = || paths::existing(&repo.root, label);

    match name {
        "pipe" => pipeline::run(repo, args),
        "sed" => pipeline::sed(&files::read_text(&path()?, label)?, args),
        "glob" => scan::run(repos, repo, args),
        "read_file" => read_file::read(&path()?, label, args, cancel),
        "list_dir" => directory::list(&path()?, label),
        "tree" => directory::Tree::new(&repo.root, repos, number(args, "max_depth", 3))
            .list(&path()?, label),
        "git_log" | "git_blame" => git::run(repo, name, args),
        _ => text(&files::read_text(&path()?, label)?, name, args),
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
        _ => Err(MISSING.with(format!("unknown tool {name:?}"))),
    }
}
