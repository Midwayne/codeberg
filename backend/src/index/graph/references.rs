use super::Graph;
use crate::api::{number, string, Result, INVALID};
use crate::workspace::{self, Repo};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;

type Location = (String, PathBuf, usize);

impl Graph<'_> {
    pub(super) fn references(&self, args: &Value, repos: &[Repo]) -> Result<Value> {
        let symbol = string(args, "symbol");
        if symbol.is_empty() {
            return Err(INVALID);
        }

        let repo = string(args, "repo");
        let prefix = string(args, "path_prefix");
        let limit = number(args, "limit", 50).min(200);
        let mut seen = HashSet::new();
        let mut graph = Vec::new();

        let edges = self
            .edges
            .iter()
            .filter(|edge| matches!(edge.kind, "calls" | "references"))
            .filter(|edge| repo.is_empty() || edge.dst.repo == repo)
            .filter(|edge| edge.dst.symbol == symbol && edge.dst.path.starts_with(prefix));

        for edge in edges.take(limit) {
            seen.insert((edge.src.repo.clone(), edge.src.path.clone(), edge.line));
            graph.push(edge.value());
        }

        let matches = text_matches(args, repos, seen, limit, limit - graph.len())?;
        let source = match (graph.is_empty(), matches.is_empty()) {
            (true, _) => "grep",
            (false, true) => "graph",
            (false, false) => "graph+grep",
        };

        Ok(json!({
            "graph": graph,
            "matches": matches,
            "partial": true,
            "limit_reached": graph.len() + matches.len() >= limit,
            "source": source,
        }))
    }
}

fn text_matches(
    args: &Value,
    repos: &[Repo],
    mut seen: HashSet<Location>,
    limit: usize,
    remaining: usize,
) -> Result<Vec<Value>> {
    let key = string(args, "repo");
    let pattern = format!(r"\b{}\b", regex::escape(string(args, "symbol")));
    let mut matches = Vec::new();

    for repo in repos
        .iter()
        .filter(|repo| key.is_empty() || repo.key == key)
    {
        if matches.len() == remaining {
            break;
        }

        // Fetch the full limit since grep can repeat graph locations.
        let options = json!({
            "repo": repo.key,
            "pattern": pattern,
            "limit": limit,
            "path_glob": string(args, "path_glob"),
        });

        let Value::Array(hits) = workspace::run(repos, "grep", &options)? else {
            continue;
        };

        for hit in hits {
            let path = PathBuf::from(string(&hit, "path"));
            let line = number(&hit, "line", 0);

            if seen.insert((repo.key.clone(), path, line)) {
                matches.push(hit);
            }

            if matches.len() == remaining {
                break;
            }
        }
    }

    Ok(matches)
}
