//! Text search over the snapshot's indexed files, for hybrid search and
//! reference lookup. Searching text already in memory avoids walking and
//! reading the project again on every query.

use super::{Index, Source};
use crate::workspace::{preview, PathFilter, Repo};
use rayon::prelude::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

/// Where and how much to search.
pub(super) struct TextQuery<'a> {
    pub expression: &'a Regex,
    pub filter: &'a PathFilter,
    pub limit: usize,
    pub per_file: usize,
}

impl Index {
    /// Matching lines in `repo`'s indexed files, in path order, shaped like
    /// `grep` hits. `None` before any file is indexed, so callers can fall
    /// back to searching the disk.
    pub(super) fn grep_indexed(&self, repo: &Repo, query: &TextQuery) -> Option<Vec<Value>> {
        if self.files.is_empty() {
            return None;
        }

        let sources: Vec<_> = self
            .files
            .range(repo.root.clone()..)
            .take_while(|(path, _)| path.starts_with(&repo.root))
            .filter_map(|(path, source)| {
                let relative = path.strip_prefix(&repo.root).ok()?;
                query.filter.matches(relative).then_some((relative, source))
            })
            .collect();

        let found: Vec<_> = sources
            .par_iter()
            .map(|(relative, source)| lines(source, relative, repo, query))
            .collect();

        Some(found.into_iter().flatten().take(query.limit).collect())
    }
}

/// Up to `per_file` matching lines of one source.
fn lines(source: &Source, relative: &Path, repo: &Repo, query: &TextQuery) -> Vec<Value> {
    let Some(text) = source
        .file
        .as_ref()
        .or(source.chunks.first())
        .map(|chunk| &chunk.text)
    else {
        return Vec::new();
    };

    let mut hits = Vec::new();
    let mut line = 1;
    let mut counted = 0;
    let mut last_line = 0;

    for found in query.expression.find_iter(text) {
        line += memchr::memchr_iter(b'\n', &text.as_bytes()[counted..found.start()]).count();
        counted = found.start();

        if line == last_line {
            continue;
        }
        last_line = line;

        let start = text[..found.start()].rfind('\n').map_or(0, |at| at + 1);
        let end = text[found.start()..]
            .find('\n')
            .map_or(text.len(), |at| found.start() + at);

        hits.push(json!({
            "repo": repo.key,
            "path": relative,
            "line": line,
            "text": preview(text[start..end].trim_end_matches('\r')),
        }));

        if hits.len() >= query.per_file.min(query.limit) {
            break;
        }
    }

    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace;

    #[test]
    fn indexed_text_matches_what_grep_finds_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(
            root.join("src/a.rs"),
            "fn retry() {}\n\nfn other() { retry(); retry() }\r\n",
        )
        .unwrap();
        std::fs::write(root.join("b.py"), "def x():\n    return retry\n").unwrap();
        let repos = [Repo {
            key: "app".into(),
            root,
        }];

        let index = Index::default().refresh(&repos).unwrap();
        let expression = Regex::new(r"\bretry\b").unwrap();
        let filter = PathFilter::new("", true).unwrap();
        let query = TextQuery {
            expression: &expression,
            filter: &filter,
            limit: 10,
            per_file: 10,
        };

        let indexed = index.grep_indexed(&repos[0], &query).unwrap();
        let args = json!({"pattern": r"\bretry\b", "limit": 10});
        let disk = workspace::run(&repos, "grep", &args).unwrap();

        assert_eq!(Value::Array(indexed), disk);
    }
}
