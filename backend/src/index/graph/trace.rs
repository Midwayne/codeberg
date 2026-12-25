use super::compact::EDGE_KINDS;
use super::Graph;
use crate::api::{number, string, Result, INVALID, MISSING};
use serde_json::{json, Value};
use std::collections::HashSet;

// Deeper traces return little beyond the hop limit and cost more each step.
const MAX_DEPTH: usize = 16;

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

    fn follows(self) -> (bool, bool) {
        match self {
            Self::Incoming => (true, false),
            Self::Outgoing => (false, true),
            Self::Both => (true, true),
        }
    }

    /// The node an edge `(src, dst)` reaches from `frontier`, if any.
    pub(super) fn neighbor(self, (src, dst): (u32, u32), frontier: &HashSet<u32>) -> Option<u32> {
        match self {
            Self::Outgoing | Self::Both if frontier.contains(&src) => Some(dst),
            Self::Incoming | Self::Both if frontier.contains(&dst) => Some(src),
            _ => None,
        }
    }

    /// Edges next to `frontier` this direction follows, in build order, so
    /// results match a scan over every edge.
    pub(super) fn edges(self, graph: &Graph, frontier: &HashSet<u32>) -> Vec<u32> {
        let (incoming, outgoing) = self.follows();

        graph.adjacent(frontier.iter().copied(), incoming, outgoing)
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

impl Graph {
    /// Trace from one definition. Same-named definitions in one repository are
    /// common (`run`, `New`), so the one at exactly `path_prefix` wins, then the
    /// first. Only matches spanning repositories need the caller to choose.
    fn start(&self, args: &Value) -> Result<u32> {
        let repo = string(args, "repo");
        let name = string(args, "name");
        let prefix = string(args, "path_prefix");

        let matches: Vec<_> = self
            .named(name)
            .iter()
            .copied()
            .filter(|&index| self.is_listed(index))
            .filter(|&index| {
                let node = self.node(index);
                (repo.is_empty() || *node.repo == *repo) && node.path.starts_with(prefix)
            })
            .collect();

        let first = *matches.first().ok_or_else(|| {
            MISSING.with(format!(
                "no graph node named {name:?}; locate it with search_graph"
            ))
        })?;

        let first_repo = &self.node(first).repo;
        if let Some(other) = matches.iter().find(|&&i| self.node(i).repo != *first_repo) {
            return Err(INVALID.with(format!(
                "{name:?} is defined in repos {first_repo:?} and {:?}; pass repo to choose one",
                self.node(*other).repo
            )));
        }

        let exact = matches
            .iter()
            .copied()
            .find(|&index| self.node(index).path.as_os_str() == prefix);

        Ok(exact.unwrap_or(first))
    }

    pub(super) fn trace(&self, args: &Value) -> Result<Value> {
        let kind = edge_kind(string(args, "edge_kind"));
        let direction = Direction::parse(string(args, "direction"))?;
        let limit = number(args, "limit", 64).min(256);
        let max_depth = number(args, "max_depth", 2).min(MAX_DEPTH);

        let mut frontier = HashSet::from([self.start(args)?]);
        let mut seen = frontier.clone();
        let mut hops = Vec::new();

        for depth in 1..=max_depth {
            let mut next = HashSet::new();

            for edge in direction.edges(self, &frontier) {
                if kind.is_some_and(|kind| kind != self.kind(edge)) {
                    continue;
                }

                let Some(target) = direction.neighbor(self.ends(edge), &frontier) else {
                    continue;
                };

                if !seen.insert(target) {
                    continue;
                }

                next.insert(target);
                let mut hop = self.edge(edge).value();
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
