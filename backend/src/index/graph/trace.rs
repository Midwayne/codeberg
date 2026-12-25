use super::{Edge, Graph};
use crate::api::{number, string, Error, Result, INVALID};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Incoming,
    Outgoing,
    Both,
}

impl Direction {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "in" => Ok(Self::Incoming),
            "out" => Ok(Self::Outgoing),
            "" | "both" => Ok(Self::Both),
            _ => Err(INVALID),
        }
    }

    pub(super) fn neighbor<'a>(
        self,
        edge: &Edge<'a>,
        frontier: &HashSet<u64>,
    ) -> Option<&'a crate::index::Chunk> {
        match self {
            Self::Outgoing | Self::Both if frontier.contains(&edge.src.id) => Some(edge.dst),
            Self::Incoming | Self::Both if frontier.contains(&edge.dst.id) => Some(edge.src),
            _ => None,
        }
    }
}

impl Graph<'_> {
    fn starting_nodes(&self, args: &Value) -> Result<HashSet<u64>> {
        let repo = string(args, "repo");
        let name = string(args, "name");
        let prefix = string(args, "path_prefix");

        let nodes: HashSet<_> = self
            .nodes
            .iter()
            .filter(|node| repo.is_empty() || node.repo == repo)
            .filter(|node| node.symbol == name && node.path.starts_with(prefix))
            .map(|node| node.id)
            .collect();

        if nodes.len() > 1 {
            return Err(INVALID);
        }

        Ok(nodes)
    }

    pub(super) fn trace(&self, args: &Value) -> Result<Value> {
        let kind = match string(args, "edge_kind") {
            "" => "calls",
            kind @ ("contains" | "defines" | "calls" | "imports" | "inherits" | "references"
            | "all") => kind,
            _ => return Err(Error(501, "NOT_IMPLEMENTED")),
        };

        let direction = Direction::parse(string(args, "direction"))?;
        let limit = number(args, "limit", 64).min(256);
        let max_depth = number(args, "max_depth", 2).min(2);

        let mut frontier = self.starting_nodes(args)?;
        let mut seen = frontier.clone();
        let mut hops = Vec::new();

        for depth in 1..=max_depth {
            let mut next = HashSet::new();

            for edge in self
                .edges
                .iter()
                .filter(|edge| kind == "all" || kind == edge.kind)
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

            frontier = next;
        }

        Ok(Value::Array(hops))
    }
}
