use super::{trace::Direction, Graph};
use crate::api::{number, string, Result};
use crate::index::Chunk;
use crate::workspace::{self, Repo};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

fn diff(repo: &Repo, spec: &str) -> Result<String> {
    workspace::git(
        &repo.root,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "-U0",
            "--end-of-options",
            spec,
            "--",
        ],
    )
}

type Hunks<'a> = BTreeMap<&'a str, Vec<std::ops::RangeInclusive<usize>>>;

fn changed_lines(header: &str) -> Option<std::ops::RangeInclusive<usize>> {
    let range = header
        .strip_prefix("@@ ")?
        .split_whitespace()
        .nth(1)?
        .strip_prefix('+')?;
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    let first = start.parse::<usize>().ok()?;
    let count = count.parse::<usize>().ok()?;

    // Anchor a deletion at its surviving line in the new file.
    Some(first..=first.saturating_add(count.saturating_sub(1)))
}

fn hunks(data: &str) -> Hunks<'_> {
    let mut paths = Hunks::new();
    let mut current = None;

    for line in data.lines() {
        if line.starts_with("diff --git ") {
            current = None;
        } else if let Some(path) = line.strip_prefix("+++ b/") {
            current = Some(paths.entry(path).or_default());
        } else if let Some(ranges) = &mut current {
            if let Some(range) = changed_lines(line) {
                ranges.push(range);
            }
        }
    }

    paths
}

fn risk(node: &Chunk, level: &str) -> Value {
    json!({
        "repo": node.repo,
        "name": node.symbol,
        "path": node.path,
        "start_line": node.start_line,
        "end_line": node.end_line,
        "risk": level,
    })
}

fn overlaps(node: &Chunk, paths: &Hunks) -> bool {
    let path = node.path.to_string_lossy();

    paths.get(path.as_ref()).is_some_and(|ranges| {
        ranges
            .iter()
            .any(|range| *range.start() <= node.end_line && *range.end() >= node.start_line)
    })
}

impl Graph {
    pub(super) fn changes(&self, args: &Value, repos: &[Repo]) -> Result<Value> {
        let repo = workspace::select(repos, string(args, "repo"))?;

        let base = args["base"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("HEAD~1");
        let head = args["head"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("HEAD");
        let mut spec = format!("{base}...{head}");
        let mut result = json!({ "base": base, "head": head });

        let data = match diff(repo, &spec) {
            Ok(data) => data,
            Err(_) => {
                spec = "HEAD".into();
                result["fallback"] = json!("working-tree-vs-HEAD");
                diff(repo, &spec)?
            }
        };

        let paths = hunks(&data);
        let limit = number(args, "limit", 40).min(200);
        let depth = number(args, "depth", 2);
        let mut seen = HashSet::new();
        let mut direct = Vec::new();

        // Reserve half the budget so callers of a large change remain visible.
        let direct_limit = if limit >= 4 { limit / 2 } else { limit };

        let changed = self.listed().filter(|&index| {
            let node = self.node(index);
            *node.repo == *repo.key && node.kind != "file" && overlaps(node, &paths)
        });

        for index in changed {
            direct.push(risk(self.node(index), "direct"));
            seen.insert(index);

            if seen.len() >= direct_limit {
                break;
            }
        }

        result["diff_spec"] = json!(spec);
        result["paths"] = json!(paths.keys().collect::<Vec<_>>());
        result["direct"] = Value::Array(direct);
        result["indirect"] = self.indirect_changes(seen, depth, limit);

        Ok(result)
    }

    fn indirect_changes(&self, mut seen: HashSet<u32>, depth: usize, limit: usize) -> Value {
        let mut indirect = Vec::new();

        for _ in 0..depth {
            let previous = seen.clone();
            let found = seen.len();

            for edge in Direction::Both.edges(self, &previous) {
                if seen.len() >= limit {
                    return Value::Array(indirect);
                }

                if self.kind(edge) != "calls" {
                    continue;
                }

                let Some(target) = Direction::Both.neighbor(self.ends(edge), &previous) else {
                    continue;
                };

                if seen.insert(target) {
                    indirect.push(risk(self.node(target), "transitive"));
                }
            }

            if seen.len() == found {
                break;
            }
        }

        Value::Array(indirect)
    }
}
