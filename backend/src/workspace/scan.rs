use crate::api::{number, string, Result, INVALID};
use crate::workspace::{read, walk, Repo};
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

// Search filters use ripgrep-style anchoring, exclusion and basename matching.
// The standalone glob tool always matches a repository-relative path.
pub(crate) fn path_filter(pattern: &str, search: bool) -> Result<impl Fn(&Path) -> bool> {
    let exclude = search && pattern.starts_with('!');
    let pattern = if exclude { &pattern[1..] } else { pattern };
    let basename = search && !pattern.contains('/');
    let pattern = if search {
        pattern.strip_prefix('/').unwrap_or(pattern)
    } else {
        pattern
    };

    let matcher = globset::GlobBuilder::new(if pattern.is_empty() { "**" } else { pattern })
        .literal_separator(true)
        .build()
        .map_err(|_| INVALID)?
        .compile_matcher();

    Ok(move |path: &Path| {
        let candidate = if basename {
            path.file_name().map(Path::new).unwrap_or(path)
        } else {
            path
        };

        matcher.is_match(candidate) != exclude
    })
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

        Ok(Self {
            expression: Regex::new(&pattern).map_err(|_| INVALID)?,
            per_file: number(args, "per_file", limit),
        })
    }

    fn matches<'a>(
        &'a self,
        data: &'a str,
        repo: &'a Repo,
        path: &'a Path,
    ) -> impl Iterator<Item = Value> + 'a {
        data.lines()
            .enumerate()
            .filter(|(_, line)| line.len() <= 512 && self.expression.is_match(line))
            .take(self.per_file)
            .map(move |(index, text)| {
                json!({
                    "repo": repo.key,
                    "path": path,
                    "line": index + 1,
                    "text": text,
                })
            })
    }
}

pub(super) fn run(repos: &[Repo], repo: &Repo, name: &str, args: &Value) -> Result<Value> {
    let pattern = string(args, "pattern");
    if pattern.is_empty() {
        return Err(INVALID);
    }

    let search = name == "grep";
    let max = if search { 200 } else { 500 };
    let limit = number(args, "limit", max).min(max);
    let glob = if search {
        string(args, "path_glob")
    } else {
        pattern
    };
    let filter = path_filter(glob, search)?;
    let grep = search
        .then(|| Grep::new(pattern, args, limit))
        .transpose()?;

    let mut hits = Vec::new();

    for entry in walk(&repo.root, repos, None).flatten() {
        let file = entry.path();
        let path = file.strip_prefix(&repo.root).map_err(|_| INVALID)?;

        if !file.is_file() || !filter(path) {
            continue;
        }

        if let Some(grep) = &grep {
            let Ok(data) = read(file) else { continue };
            let remaining = limit - hits.len();

            hits.extend(grep.matches(&data, repo, path).take(remaining));
        } else {
            hits.push(json!({ "repo": repo.key, "path": path }));
        }

        if hits.len() == limit {
            break;
        }
    }

    Ok(Value::Array(hits))
}
