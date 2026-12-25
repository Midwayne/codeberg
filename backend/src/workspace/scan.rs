//! Path filters, grep and glob over a single repository.

use crate::api::{number, string, Result, INVALID};
use crate::workspace::files::{binary, walk, Walk};
use crate::workspace::Repo;
use regex::Regex;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::Path;

const PREVIEW_BYTES: usize = 512;

/// A ripgrep-style `--glob` for search tools, or a plain relative-path glob.
pub(crate) struct PathFilter {
    matcher: globset::GlobMatcher,
    exclude: bool,
    basename: bool,
}

impl PathFilter {
    /// Search filters support `!` exclusion and match slash-free globs against
    /// any path component, so `!tests` skips a tests folder. The glob tool
    /// always matches the whole repository-relative path.
    pub(crate) fn new(pattern: &str, search: bool) -> Result<Self> {
        let exclude = search && pattern.starts_with('!');
        let body = if exclude { &pattern[1..] } else { pattern };
        // A slash anywhere, including a leading one, anchors the glob.
        let basename = search && !body.contains('/');
        let body = if search {
            body.strip_prefix('/').unwrap_or(body)
        } else {
            body
        };

        let matcher = globset::GlobBuilder::new(if body.is_empty() { "**" } else { body })
            .literal_separator(true)
            .build()
            .map_err(|error| INVALID.with(format!("invalid glob {pattern:?}: {error}")))?
            .compile_matcher();

        Ok(Self {
            matcher,
            exclude,
            basename,
        })
    }

    pub(crate) fn matches(&self, path: &Path) -> bool {
        if !self.exclude {
            return self.is_match(path);
        }

        // An excluded directory hides everything below it.
        !path
            .ancestors()
            .filter(|ancestor| !ancestor.as_os_str().is_empty())
            .any(|ancestor| self.is_match(ancestor))
    }

    fn is_match(&self, path: &Path) -> bool {
        match path.file_name().filter(|_| self.basename) {
            Some(name) => self.matcher.is_match(name),
            None => self.matcher.is_match(path),
        }
    }
}

struct Grep {
    expression: Regex,
    per_file: usize,
}

impl Grep {
    fn new(pattern: &str, args: &Value, limit: usize) -> Result<Self> {
        let pattern = if args["literal"] == true {
            regex::escape(pattern)
        } else {
            pattern.to_owned()
        };

        let expression =
            Regex::new(&pattern).map_err(|error| INVALID.with(format!("grep: {error}")))?;

        Ok(Self {
            expression,
            per_file: number(args, "per_file", limit),
        })
    }

    /// Stream one file so large files cost only what is kept.
    fn file(&self, file: &Path, repo: &Repo, path: &Path, limit: usize) -> Vec<Value> {
        let Ok(handle) = std::fs::File::open(file) else {
            return Vec::new();
        };
        let mut reader = BufReader::new(handle);

        if reader.fill_buf().map_or(true, binary) {
            return Vec::new();
        }

        let mut hits = Vec::new();
        let mut line = Vec::new();
        let mut number = 0;

        while hits.len() < limit.min(self.per_file) {
            line.clear();
            if !matches!(reader.read_until(b'\n', &mut line), Ok(1..)) {
                break;
            }

            number += 1;
            let text = String::from_utf8_lossy(&line);
            let text = text.trim_end_matches(['\n', '\r']);

            if self.expression.is_match(text) {
                hits.push(json!({
                    "repo": repo.key,
                    "path": path,
                    "line": number,
                    "text": preview(text),
                }));
            }
        }

        hits
    }
}

/// Minified bundles put megabytes on one line; keep the location and a preview.
fn preview(text: &str) -> String {
    if text.len() <= PREVIEW_BYTES {
        return text.to_owned();
    }

    let cut = text.floor_char_boundary(PREVIEW_BYTES);
    format!("{} [... omitted end of long line]", &text[..cut])
}

pub(super) fn run(repos: &[Repo], repo: &Repo, name: &str, args: &Value) -> Result<Value> {
    let pattern = string(args, "pattern");
    if pattern.is_empty() {
        return Err(INVALID.with(format!("{name}: empty pattern")));
    }

    let search = name == "grep";
    let max = if search { 200 } else { 500 };
    let limit = number(args, "limit", max).min(max);
    let glob = if search {
        string(args, "path_glob")
    } else {
        pattern
    };
    let filter = PathFilter::new(glob, search)?;
    let grep = search
        .then(|| Grep::new(pattern, args, limit))
        .transpose()?;
    let policy = if search { Walk::Search } else { Walk::Files };

    let mut hits = Vec::new();

    for entry in walk(&repo.root, repos, policy).flatten() {
        let file = entry.path();
        let path = file.strip_prefix(&repo.root).unwrap_or(file);

        if !entry.file_type().is_some_and(|kind| kind.is_file()) || !filter.matches(path) {
            continue;
        }

        match &grep {
            Some(grep) => hits.extend(grep.file(file, repo, path, limit - hits.len())),
            None => hits.push(json!({ "repo": repo.key, "path": path })),
        }

        if hits.len() >= limit {
            break;
        }
    }

    Ok(Value::Array(hits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_exclusions_hide_matching_folders_and_basenames_match_any_depth() {
        let tests = PathFilter::new("!tests", true).unwrap();
        assert!(!tests.matches(Path::new("tests/unit/a.rs")));
        assert!(!tests.matches(Path::new("src/tests")));
        assert!(tests.matches(Path::new("src/testsuite.rs")));

        let rust = PathFilter::new("*.rs", true).unwrap();
        assert!(rust.matches(Path::new("deep/dir/lib.rs")));

        let anchored = PathFilter::new("*.rs", false).unwrap();
        assert!(!anchored.matches(Path::new("deep/dir/lib.rs")));
    }

    #[test]
    fn long_lines_keep_a_char_aligned_preview() {
        let line = format!("{}é{}", "a".repeat(511), "b".repeat(600));
        let shown = preview(&line);

        assert!(shown.starts_with(&"a".repeat(511)));
        assert!(shown.ends_with("[... omitted end of long line]"));
        assert!(shown.len() < 600);
    }
}
