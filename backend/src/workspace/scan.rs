//! Path filters and glob over a single repository.

use crate::api::{number, string, Result, INVALID};
use crate::workspace::files::{walk, Walk};
use crate::workspace::Repo;
use serde_json::{json, Value};
use std::path::Path;

const MAX_FILES: usize = 500;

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

pub(super) fn run(repos: &[Repo], repo: &Repo, args: &Value) -> Result<Value> {
    let pattern = string(args, "pattern");
    if pattern.is_empty() {
        return Err(INVALID.with("glob: empty pattern"));
    }

    let limit = number(args, "limit", MAX_FILES).min(MAX_FILES);
    let filter = PathFilter::new(pattern, false)?;
    let mut hits = Vec::new();

    for entry in walk(&repo.root, repos, Walk::Files).flatten() {
        let file = entry.path();
        let path = super::posix_path(file.strip_prefix(&repo.root).unwrap_or(file));

        if !entry.file_type().is_some_and(|kind| kind.is_file()) || !filter.matches(&path) {
            continue;
        }

        hits.push(json!({ "repo": repo.key, "path": path }));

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
}
