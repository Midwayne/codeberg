use super::Graph;
use crate::api::{number, string, Result, INVALID};
use crate::workspace::{self, Repo};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;

type Location = (String, PathBuf, usize);

// Incoming uses: calls, inheritance, imports and non-call references.
const KINDS: [&str; 4] = ["calls", "inherits", "imports", "references"];

impl Graph {
    pub(super) fn references(
        &self,
        args: &Value,
        repos: &[Repo],
        graph_error: Option<String>,
    ) -> Result<Value> {
        let symbol = string(args, "symbol");
        if symbol.is_empty() {
            return Err(INVALID.with("find_references requires a symbol"));
        }

        let repo = string(args, "repo");
        let prefix = string(args, "path_prefix");
        let limit = number(args, "limit", 50).min(200);
        let mut seen = HashSet::new();
        let mut graph = Vec::new();

        let edges = self
            .adjacent(self.named(symbol).iter().copied(), true, false)
            .into_iter()
            .map(|index| self.edge(index))
            .filter(|edge| KINDS.contains(&edge.kind))
            .filter(|edge| repo.is_empty() || *edge.dst.repo == *repo)
            .filter(|edge| edge.dst.path.starts_with(prefix));

        for edge in edges.take(limit) {
            seen.insert((
                edge.src.repo.to_string(),
                edge.src.path.to_path_buf(),
                edge.line,
            ));
            graph.push(edge.value());
        }

        let lexical = text_matches(args, repos, seen, limit - graph.len());
        let (matches, lexical_error) = (lexical.matches, lexical.error);

        if let Some(error) = lexical
            .failure
            .filter(|_| graph.is_empty() && matches.is_empty())
        {
            return Err(error);
        }

        let source = match (graph.is_empty(), matches.is_empty()) {
            (true, _) => "grep",
            (false, true) => "graph",
            (false, false) => "graph+grep",
        };

        let mut result = json!({
            "graph": graph,
            "matches": matches,
            "partial": true,
            "limit_reached": graph.len() + matches.len() >= limit,
            "source": source,
        });

        if let Some(error) = graph_error {
            result["graph_error"] = json!(error);
        }
        if let Some(error) = lexical_error {
            result["lexical_error"] = json!(error);
        }

        Ok(result)
    }
}

struct Lexical {
    matches: Vec<Value>,
    error: Option<String>,
    failure: Option<crate::api::Error>,
}

/// Word-boundary matches the graph did not already report. A failing root
/// is reported in `lexical_error` instead of discarding the other results.
fn text_matches(
    args: &Value,
    repos: &[Repo],
    mut seen: HashSet<Location>,
    remaining: usize,
) -> Lexical {
    let key = string(args, "repo");
    let pattern = format!(r"\b{}\b", regex::escape(string(args, "symbol")));
    let mut lexical = Lexical {
        matches: Vec::new(),
        error: None,
        failure: None,
    };

    for repo in repos
        .iter()
        .filter(|repo| key.is_empty() || repo.key == key)
    {
        if lexical.matches.len() >= remaining {
            break;
        }

        // Fetch extra since grep can repeat graph locations.
        let options = json!({
            "repo": repo.key,
            "pattern": pattern,
            "limit": remaining + seen.len(),
            "path_glob": string(args, "path_glob"),
        });

        let hits = match workspace::run(repos, "grep", &options) {
            Ok(Value::Array(hits)) => hits,
            Ok(_) => continue,
            Err(error) => {
                lexical.error = Some(format!("{}: {}", repo.key, error.message()));
                lexical.failure = Some(error);
                continue;
            }
        };

        for hit in hits {
            let path = PathBuf::from(string(&hit, "path"));
            let line = number(&hit, "line", 0);

            if lexical.matches.len() < remaining && seen.insert((repo.key.clone(), path, line)) {
                lexical.matches.push(hit);
            }
        }
    }

    lexical
}
