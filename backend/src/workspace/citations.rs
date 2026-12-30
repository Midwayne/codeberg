//! Select a cited file and its line window across project roots.
use super::{parse_roots, paths, read_file, Repo};
use crate::api::Result;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io;
use tokio_util::sync::CancellationToken;

const LEAD_LINES: usize = 200;

#[derive(Deserialize)]
struct Window {
    content: String,
    start_line: usize,
    total_lines: usize,
    #[serde(default)]
    truncated: bool,
}

impl Window {
    fn last_line(&self) -> usize {
        self.start_line + memchr::memchr_iter(b'\n', self.content.as_bytes()).count()
    }

    fn response(self, repo: &Repo, path: &str) -> Value {
        let mut result = json!({
            "repo": repo.key,
            "path": path,
            "content": self.content,
            "startLine": self.start_line,
            "totalLines": self.total_lines,
        });

        if self.truncated {
            result["truncated"] = true.into();
        }
        result
    }
}

enum Candidate {
    Directory,
    SpecialFile,
    Source(Window),
}

fn around(repo: &Repo, path: &str, line: usize, cancel: &CancellationToken) -> Result<Candidate> {
    let file = paths::existing(&repo.root, path)?;
    let kind = file.metadata()?.file_type();

    if kind.is_dir() {
        return Ok(Candidate::Directory);
    }

    if !kind.is_file() {
        return Ok(Candidate::SpecialFile);
    }

    let read = |start| -> Result<Window> {
        let value = read_file::read(&file, path, &json!({"start_line":start}), Some(cancel))?;
        serde_json::from_value(value).map_err(|error| io::Error::other(error).into())
    };

    let whole = read(1)?;
    if !whole.truncated || whole.last_line() >= line {
        return Ok(Candidate::Source(whole));
    }

    let target = line.min(whole.total_lines);
    let lead = read(target.saturating_sub(LEAD_LINES).max(1))?;
    if lead.last_line() >= target {
        return Ok(Candidate::Source(lead));
    }

    read(target).map(Candidate::Source)
}

fn explicit<'a>(repos: &'a [Repo], path: &'a str) -> Vec<(&'a Repo, &'a str)> {
    let mut roots = Vec::new();
    let mut keys = Vec::new();

    for repo in repos {
        if let Some(root) = repo.root.to_str() {
            if let Some(relative) = path.strip_prefix(&format!("{}/", root.trim_end_matches('/'))) {
                roots.push((repo, relative));
            }
        }

        if let Some(relative) = path.strip_prefix(&format!("{}/", repo.key)) {
            keys.push((repo, relative));
        }
    }

    roots.sort_by_key(|(_, relative)| relative.len());
    roots.extend(keys);
    roots
}

fn choose<'a>(
    candidates: impl Iterator<Item = (&'a Repo, &'a str)>,
    line: usize,
    first_only: bool,
    cancel: &CancellationToken,
) -> io::Result<Option<Value>> {
    let mut failure = None;
    let mut matches = Vec::new();

    for (repo, path) in candidates {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }

        let candidate = around(repo, path, line, cancel);
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }

        match candidate {
            Ok(Candidate::Source(window)) if first_only => {
                return Ok(Some(window.response(repo, path)))
            }
            Ok(Candidate::Source(window)) => matches.push((repo, path, window)),
            Ok(Candidate::Directory) => {}
            // The packaged tool can consume streams. A miss here could
            // incorrectly select another copy before the caller delegates.
            Ok(Candidate::SpecialFile) => return Err(io::ErrorKind::Unsupported.into()),
            Err(error) if error.status() < 500 => {}
            Err(error) => {
                failure.get_or_insert_with(|| io::Error::other(error.to_string()));
            }
        }
    }

    if matches.is_empty() {
        return failure.map_or(Ok(None), Err);
    }

    let best = matches
        .iter()
        .position(|(_, _, window)| window.total_lines >= line)
        .unwrap_or(0);
    let (repo, path, window) = matches.remove(best);
    let mut result = window.response(repo, path);
    if !matches.is_empty() {
        result["alsoIn"] = json!(matches
            .iter()
            .map(|(repo, _, _)| &repo.key)
            .collect::<Vec<_>>());
    }

    Ok(Some(result))
}

/// Accept the same keyed roots as the daemon. For isolated fixtures only.
pub fn read_citation(config: &str, path: &str, line: usize) -> io::Result<Option<Value>> {
    from_repos(&parse_roots(config)?, path, line, &CancellationToken::new())
}

pub(crate) fn from_repos(
    repos: &[Repo],
    path: &str,
    line: usize,
    cancel: &CancellationToken,
) -> io::Result<Option<Value>> {
    if line == 0 || path.trim().is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let path = path.trim();
    let clean = path.strip_prefix("./").unwrap_or(path);

    if let Some(source) = choose(explicit(repos, clean).into_iter(), line, true, cancel)? {
        return Ok(Some(source));
    }

    choose(repos.iter().map(|repo| (repo, clean)), line, false, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_lookup_cannot_fall_through_to_a_different_copy() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("file"), "another copy").unwrap();
        let roots = parse_roots(&format!("sample\t{}", home.path().display())).unwrap();

        let cancel = CancellationToken::new();
        cancel.cancel();
        let error = from_repos(&roots, "file", 1, &cancel).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    }
}
