use super::Graph;
use crate::api::{number, string, Error, Result, MISSING};
use crate::index::Chunk;
use crate::workspace::Repo;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::process::Command;

fn diff(repo: &Repo, spec: &str) -> Result<String> {
    let output = Command::new("git")
        .current_dir(&repo.root)
        .args([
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
        ])
        .output()?;
    if !output.status.success() {
        return Err(Error(500, "IO_ERROR"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn hunks(data: &str) -> BTreeMap<&str, Vec<(usize, usize)>> {
    let mut paths = BTreeMap::new();
    let mut current = None;
    for line in data.lines() {
        if line.starts_with("diff --git ") {
            current = None
        }
        if let Some(path) = line.strip_prefix("+++ b/") {
            current = Some(path);
            paths.entry(path).or_insert_with(Vec::new);
        }
        if let Some(path) = current {
            if line.starts_with("@@ ") {
                let Some(range) = line
                    .split_whitespace()
                    .nth(2)
                    .and_then(|s| s.strip_prefix('+'))
                else {
                    continue;
                };
                let (start, count) = range.split_once(',').unwrap_or((range, "1"));
                if let (Ok(first), Ok(n)) = (start.parse::<usize>(), count.parse::<usize>()) {
                    paths
                        .get_mut(path)
                        .unwrap()
                        .push((first, first.saturating_add(n.max(1) - 1)));
                }
            }
        }
    }
    paths
}

fn risk(node: &Chunk, level: &str) -> Value {
    json!({"repo":node.repo,"name":node.symbol,"path":node.path,"start_line":node.start_line,"end_line":node.end_line,"risk":level})
}

impl Graph<'_> {
    pub(super) fn changes(&self, a: &Value, repos: &[Repo]) -> Result<Value> {
        let repo = match (string(a, "repo"), repos) {
            ("", [repo]) => repo,
            (key, _) => repos.iter().find(|r| r.key == key).ok_or(MISSING)?,
        };
        let base = a["base"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("HEAD~1");
        let head = a["head"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("HEAD");
        let mut spec = format!("{base}...{head}");
        let mut result = json!({"base":base,"head":head});
        let data = match diff(repo, &spec) {
            Ok(data) => data,
            Err(_) => {
                spec = "HEAD".into();
                result["fallback"] = json!("working-tree-vs-HEAD");
                diff(repo, &spec)?
            }
        };
        let paths = hunks(&data);
        result["diff_spec"] = json!(spec);
        result["paths"] = json!(paths.keys().collect::<Vec<_>>());
        let limit = number(a, "limit", 40).min(200);
        let mut direct = vec![];
        let mut indirect = vec![];
        let mut seen = HashSet::new();
        for &n in &self.nodes {
            if n.repo != repo.key {
                continue;
            }
            if let Some(ranges) = paths.get(n.path.to_string_lossy().as_ref()) {
                if ranges
                    .iter()
                    .any(|&(start, end)| start <= n.end_line && end >= n.start_line)
                {
                    direct.push(risk(n, "direct"));
                    seen.insert(n.id);
                    if seen.len() >= limit {
                        break;
                    }
                }
            }
        }
        for _ in 0..number(a, "depth", 2).min(2) {
            let prev = seen.clone();
            for e in self.edges.iter().filter(|e| e.kind == "calls") {
                if seen.len() >= limit {
                    break;
                }
                let target = if prev.contains(&e.src.id) {
                    e.dst
                } else if prev.contains(&e.dst.id) {
                    e.src
                } else {
                    continue;
                };
                if seen.insert(target.id) {
                    indirect.push(risk(target, "transitive"))
                }
            }
        }
        result["direct"] = json!(direct);
        result["indirect"] = json!(indirect);
        Ok(result)
    }
}
