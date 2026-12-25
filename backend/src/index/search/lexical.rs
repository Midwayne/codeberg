use crate::api::{number, string, Result, INVALID};
use crate::index::{chunk_kind, text_search::TextQuery, Index};
use crate::workspace::{self, PathFilter, Repo};
use regex::Regex;
use serde_json::{json, Value};

fn pattern(query: &str) -> Option<String> {
    const STOP: &str =
        "the a an is are was where how what which does do in of to for and or with from by on at";
    let mut best = "";
    let mut code = "";

    for raw in query.split_whitespace() {
        let word = raw.trim_matches(|c| ".,;:!?\"'()[]{}".contains(c));
        if word.len() < 3
            || STOP
                .split_whitespace()
                .any(|s| s.eq_ignore_ascii_case(word))
        {
            continue;
        }

        if word.len() > best.len() {
            best = word;
        }
        if word.len() > code.len()
            && (word.contains(['_', '-'])
                || word.chars().any(|c| c.is_ascii_digit())
                || word.chars().skip(1).any(|c| c.is_ascii_uppercase()))
        {
            code = word;
        }
    }

    if best.is_empty() {
        return None;
    }

    let term = if code.is_empty() { best } else { code };
    let boundary = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            r"\b"
        } else {
            ""
        }
    };

    Some(format!(
        "(?i){}{}{}",
        boundary(term.chars().next()?),
        regex::escape(term),
        boundary(term.chars().next_back()?)
    ))
}

/// Lexical matches before anything is indexed, straight from the disk.
fn grep_disk(
    repos: &[Repo],
    repo: &Repo,
    pattern: &str,
    args: &Value,
    limit: usize,
) -> Result<Vec<Value>> {
    let options = json!({
        "repo": repo.key,
        "pattern": pattern,
        "path_glob": string(args, "path_glob"),
        "limit": limit,
        "per_file": 2,
    });

    match workspace::run(repos, "grep", &options)? {
        Value::Array(lines) => Ok(lines),
        _ => Ok(Vec::new()),
    }
}

pub(super) fn priority(path: &str, query: &str) -> (u8, f64) {
    let path = format!("/{}", path.to_lowercase());
    let request = query
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| {
            matches!(
                *w,
                "test" | "tests" | "spec" | "specs" | "generated" | "build"
            )
        })
        .unwrap_or("");

    if ["/build/", "/generated/", "/target/", "/node_modules/"]
        .iter()
        .any(|d| path.contains(d))
    {
        return if matches!(request, "generated" | "build") {
            (0, 1.05)
        } else {
            (3, 0.9)
        };
    }

    if path.contains("/tests/")
        || path.contains("/test/")
        || path.ends_with("_test.go")
        || path.ends_with(".spec.ts")
    {
        return if matches!(request, "test" | "tests" | "spec" | "specs") {
            (0, 1.05)
        } else {
            (2, 0.85)
        };
    }

    (1, 1.0)
}

pub(super) fn key(v: &Value) -> (&str, &str) {
    (string(v, "repo"), string(v, "path"))
}

impl Index {
    pub(super) fn matches(&self, args: &Value, repos: &[Repo], limit: usize) -> Result<Vec<Value>> {
        let query = string(args, "query");
        let Some(pattern) = pattern(query) else {
            return Ok(Vec::new());
        };

        let scope = string(args, "repo");
        let kind = chunk_kind(string(args, "kind"));
        let lowered = query.to_lowercase();
        let roots: Vec<_> = repos
            .iter()
            .filter(|repo| scope.is_empty() || repo.key == scope)
            .collect();
        let quota = (limit / roots.len().max(1)).max(1);
        let expression = Regex::new(&pattern).map_err(|error| INVALID.with(error.to_string()))?;
        let filter = PathFilter::new(string(args, "path_glob"), true)?;
        let query = TextQuery {
            expression: &expression,
            filter: &filter,
            limit: quota,
            per_file: 2,
        };
        let mut found = Vec::new();

        for repo in roots {
            let lines = match self.grep_indexed(repo, &query) {
                Some(lines) => lines,
                None => grep_disk(repos, repo, &pattern, args, quota)?,
            };

            let eligible = lines
                .into_iter()
                .filter(|hit| self.matches_kind(repo, hit, kind));
            found.extend(eligible.take(limit - found.len()));

            if found.len() == limit {
                break;
            }
        }

        let order = |hit: &Value| priority(string(hit, "path"), &lowered).0;
        found.sort_by(|left, right| {
            order(left)
                .cmp(&order(right))
                .then_with(|| key(left).cmp(&key(right)))
                .then_with(|| number(left, "line", 0).cmp(&number(right, "line", 0)))
        });

        Ok(found)
    }

    fn matches_kind(&self, repo: &Repo, hit: &Value, kind: Option<&str>) -> bool {
        let Some(kind) = kind else {
            return true;
        };

        let path = repo.root.join(string(hit, "path"));
        let line = number(hit, "line", 0);

        self.files.get(&path).is_some_and(|file| {
            file.chunks.iter().any(|chunk| {
                chunk.kind == kind && (chunk.start_line..=chunk.end_line).contains(&line)
            })
        })
    }
}
