use super::{Edge, Graph};
use crate::api::{number, string, Result, INVALID, MISSING};
use crate::index::Chunk;
use serde_json::{json, Value};
use std::collections::HashSet;

const EDGE_KINDS: [&str; 6] = [
    "contains",
    "defines",
    "calls",
    "imports",
    "inherits",
    "references",
];

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Incoming,
    Outgoing,
    Both,
}

impl Direction {
    fn parse(value: &str) -> Result<Self> {
        match value.to_ascii_lowercase().as_str() {
            "in" => Ok(Self::Incoming),
            "out" => Ok(Self::Outgoing),
            "" | "both" => Ok(Self::Both),
            _ => Err(INVALID.with(format!("direction {value:?} must be in, out or both"))),
        }
    }

    pub(super) fn neighbor<'a>(
        self,
        edge: &Edge<'a>,
        frontier: &HashSet<u64>,
    ) -> Option<&'a Chunk> {
        match self {
            Self::Outgoing | Self::Both if frontier.contains(&edge.src.id) => Some(edge.dst),
            Self::Incoming | Self::Both if frontier.contains(&edge.dst.id) => Some(edge.src),
            _ => None,
        }
    }
}

/// `None` follows every kind. An unrecognized kind falls back to calls.
fn edge_kind(value: &str) -> Option<&'static str> {
    if value.eq_ignore_ascii_case("all") {
        return None;
    }

    let kind = EDGE_KINDS
        .into_iter()
        .find(|kind| kind.eq_ignore_ascii_case(value));
    Some(kind.unwrap_or("calls"))
}

impl Graph<'_> {
    /// Trace from one definition. Same-named definitions in one repository are
    /// common (`run`, `New`), so the one at exactly `path_prefix` wins, then the
    /// first. Only matches spanning repositories need the caller to choose.
    fn start(&self, args: &Value) -> Result<u64> {
        let repo = string(args, "repo");
        let name = string(args, "name");
        let prefix = string(args, "path_prefix");

        let matches: Vec<_> = self
            .nodes
            .iter()
            .filter(|node| repo.is_empty() || node.repo == repo)
            .filter(|node| node.symbol == name && node.path.starts_with(prefix))
            .collect();

        let first = matches.first().ok_or_else(|| {
            MISSING.with(format!(
                "no graph node named {name:?}; locate it with search_graph"
            ))
        })?;

        if let Some(other) = matches.iter().find(|node| node.repo != first.repo) {
            return Err(INVALID.with(format!(
                "{name:?} is defined in repos {:?} and {:?}; pass repo to choose one",
                first.repo, other.repo
            )));
        }

        let exact = matches.iter().find(|node| node.path.as_os_str() == prefix);
        Ok(exact.unwrap_or(first).id)
    }

    pub(super) fn trace(&self, args: &Value) -> Result<Value> {
        let kind = edge_kind(string(args, "edge_kind"));
        let direction = Direction::parse(string(args, "direction"))?;
        let limit = number(args, "limit", 64).min(256);
        let max_depth = number(args, "max_depth", 2);

        let mut frontier = HashSet::from([self.start(args)?]);
        let mut seen = frontier.clone();
        let mut hops = Vec::new();

        for depth in 1..=max_depth {
            let mut next = HashSet::new();

            for edge in self
                .edges
                .iter()
                .filter(|edge| kind.is_none_or(|k| k == edge.kind))
            {
                let Some(target) = direction.neighbor(edge, &frontier) else {
                    continue;
                };

                if !seen.insert(target.id) {
                    continue;
                }

                next.insert(target.id);
                let mut hop = edge.value();
                hop["depth"] = json!(depth);
                hops.push(hop);

                if hops.len() >= limit {
                    return Ok(Value::Array(hops));
                }
            }

            if next.is_empty() {
                break;
            }

            frontier = next;
        }

        Ok(Value::Array(hops))
    }
}
