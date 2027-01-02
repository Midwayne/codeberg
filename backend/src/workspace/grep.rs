//! The grep tool: ripgrep's searcher over files from an ordered walk.
//!
//! Files are searched in parallel batches taken from the walk in path order,
//! and each batch's hits are kept in that order, so results and the point at
//! which the limit stops the search match a sequential search.

use crate::api::{number, string, Result, INVALID};
use crate::workspace::files::{walk, Walk};
use crate::workspace::scan::PathFilter;
use crate::workspace::Repo;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{sinks::Lossy, BinaryDetection, Searcher, SearcherBuilder};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MAX_HITS: usize = 200;
const PREVIEW_BYTES: usize = 512;

// Files per parallel batch: large enough to keep every core busy, small
// enough that a satisfied limit stops the search soon after.
const BATCH: usize = 64;

struct Grep {
    matcher: RegexMatcher,
    per_file: usize,
}

impl Grep {
    fn new(pattern: &str, args: &Value, limit: usize) -> Result<Self> {
        let pattern = if args["literal"] == true {
            regex::escape(pattern)
        } else {
            pattern.to_owned()
        };

        let matcher = RegexMatcherBuilder::new()
            .line_terminator(Some(b'\n'))
            .build(&pattern)
            .map_err(|error| INVALID.with(format!("grep: {error}")))?;

        Ok(Self {
            matcher,
            per_file: number(args, "per_file", limit),
        })
    }

    fn searcher() -> Searcher {
        // Like ripgrep, a NUL byte marks a binary file and ends its search.
        SearcherBuilder::new()
            .binary_detection(BinaryDetection::quit(b'\0'))
            .line_number(true)
            .build()
    }

    /// Up to `limit` matching lines of one file. Unreadable files have none.
    fn file(&self, file: &Path, repo: &Repo, path: &Path, limit: usize) -> Vec<Value> {
        let cap = limit.min(self.per_file);
        let mut hits = Vec::new();

        let sink = Lossy(|number, line| {
            hits.push(json!({
                "repo": repo.key,
                "path": path,
                "line": number,
                "text": preview(line.trim_end_matches(['\n', '\r'])),
            }));

            Ok(hits.len() < cap)
        });

        if cap > 0
            && Self::searcher()
                .search_path(&self.matcher, file, sink)
                .is_err()
        {
            return Vec::new();
        }

        hits
    }
}

/// Minified bundles put megabytes on one line; keep the location and a preview.
pub(crate) fn preview(text: &str) -> String {
    if text.len() <= PREVIEW_BYTES {
        return text.to_owned();
    }

    let cut = text.floor_char_boundary(PREVIEW_BYTES);
    format!("{} [... omitted end of long line]", &text[..cut])
}

pub(super) fn run(repos: &[Repo], args: &Value) -> Result<Value> {
    let roots = super::search_roots(repos, string(args, "repo"))?;
    let limit = number(args, "limit", MAX_HITS).min(MAX_HITS);
    search_roots(repos, &roots, args, limit).map(Value::Array)
}

/// Search just the supplied owners, keeping a single limit across them.
pub(crate) fn search_roots(
    repos: &[Repo],
    roots: &[&Repo],
    args: &Value,
    limit: usize,
) -> Result<Vec<Value>> {
    let pattern = string(args, "pattern");
    if pattern.is_empty() {
        return Err(INVALID.with("grep: empty pattern"));
    }

    let filter = PathFilter::new(string(args, "path_glob"), true)?;
    let grep = Grep::new(pattern, args, limit)?;

    let mut hits = Vec::new();

    for repo in roots {
        let mut files = walk(&repo.root, repos, Walk::Search)
            .flatten()
            .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
            .map(|entry| entry.into_path())
            .filter(|file| filter.matches(&relative(file, repo)));

        while hits.len() < limit {
            let batch: Vec<_> = files.by_ref().take(BATCH).collect();
            if batch.is_empty() {
                break;
            }

            search(&grep, repo, &batch, limit, &mut hits);
        }

        if hits.len() >= limit {
            break;
        }
    }

    Ok(hits)
}

fn relative(file: &Path, repo: &Repo) -> PathBuf {
    super::posix_path(file.strip_prefix(&repo.root).unwrap_or(file))
}

/// Search `files` in parallel and append their hits in path order.
fn search(grep: &Grep, repo: &Repo, files: &[PathBuf], limit: usize, hits: &mut Vec<Value>) {
    let remaining = limit.saturating_sub(hits.len());

    let found: Vec<_> = files
        .par_iter()
        .map(|file| grep.file(file, repo, &relative(file, repo), remaining))
        .collect();

    for file_hits in found {
        let room = limit.saturating_sub(hits.len());
        hits.extend(file_hits.into_iter().take(room));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_keep_a_char_aligned_preview() {
        let line = format!("{}é{}", "a".repeat(511), "b".repeat(600));
        let shown = preview(&line);

        assert!(shown.starts_with(&"a".repeat(511)));
        assert!(shown.ends_with("[... omitted end of long line]"));
        assert!(shown.len() < 600);
    }
}
