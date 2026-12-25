//! Which definitions a name or member use may mean.

use crate::index::Chunk;
use std::collections::{HashMap, HashSet};
use std::path::Path;

type Defs<'a> = HashMap<(&'a str, &'a str), Vec<&'a Chunk>>;

// Matches the C graph: ambiguous names link up to eight candidates, with
// confidence scaled down by how many there are.
const MAX_CANDIDATES: usize = 8;
const SAME_FILE: f64 = 0.9;
const GLOBAL: f64 = 0.75;

/// Definitions a use may mean. `confidence` is set only when several match.
pub(super) struct Candidates<'a> {
    pub nodes: Vec<&'a Chunk>,
    pub confidence: Option<f64>,
}

impl<'a> Candidates<'a> {
    fn none() -> Self {
        Self {
            nodes: Vec::new(),
            confidence: None,
        }
    }

    fn of(mut nodes: Vec<&'a Chunk>, local: bool) -> Self {
        nodes.truncate(MAX_CANDIDATES);

        let confidence = match nodes.len() {
            0 | 1 => None,
            _ if local => Some(SAME_FILE),
            n => Some(GLOBAL * (3.0 / n as f64).min(1.0)),
        };

        Self { nodes, confidence }
    }
}

pub(super) struct Resolver<'a> {
    defs: Defs<'a>,
    parents: HashMap<(&'a str, &'a str), &'a str>,
}

impl<'a> Resolver<'a> {
    pub(super) fn new(nodes: &[&'a Chunk]) -> Self {
        let mut defs = Defs::new();
        let mut parents = HashMap::new();
        for &node in nodes {
            defs.entry((&node.repo, &node.symbol))
                .or_default()
                .push(node);
            for u in node.uses.iter().filter(|u| u.kind == "inherits") {
                parents.insert((&*node.repo, node.symbol.as_str()), u.name.as_str());
            }
        }
        Self { defs, parents }
    }

    pub(super) fn resolve(
        &self,
        src: &Chunk,
        name: &str,
        receiver: Option<&str>,
        line: usize,
    ) -> Candidates<'a> {
        let Some(candidates) = self.defs.get(&(&*src.repo, name)) else {
            return Candidates::none();
        };

        match receiver {
            Some(receiver) => self.member(src, candidates, receiver),
            None => Self::named(src, candidates, name, line),
        }
    }

    /// `receiver.name(...)`: methods of the receiver's type and its parents.
    /// When the type is unknown, any method with that name may be meant.
    fn member(&self, src: &Chunk, candidates: &[&'a Chunk], receiver: &str) -> Candidates<'a> {
        let known = match receiver {
            "this" | "self" => src.scope.owner.as_deref(),
            r => match src.scope.bindings.get(r).map(String::as_str) {
                Some("") => None,
                Some(ty) => Some(ty),
                None if self.is_type(src, r) => Some(r),
                None => None,
            },
        };

        let Some(mut ty) = known else {
            let methods = candidates
                .iter()
                .copied()
                .filter(|d| d.scope.owner.is_some());
            let unknown = !matches!(receiver, "this" | "self");

            return Candidates::of(methods.filter(|_| unknown).collect(), false);
        };

        let mut visited = HashSet::new();
        while !ty.is_empty() && visited.insert(ty) {
            let owned = |d: &&&Chunk| d.scope.owner.as_deref() == Some(ty);
            let local: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|d| d.same_file(src) && owned(&d))
                .collect();
            if !local.is_empty() {
                return Candidates::of(local, true);
            }

            let methods: Vec<_> = candidates.iter().copied().filter(|d| owned(&d)).collect();
            if !methods.is_empty() {
                return Candidates::of(methods, false);
            }

            let Some(parent) = self.parents.get(&(&*src.repo, ty)) else {
                break;
            };
            ty = parent;
        }

        Candidates::none()
    }

    fn is_type(&self, src: &Chunk, name: &str) -> bool {
        self.defs.get(&(&*src.repo, name)).is_some_and(|defs| {
            defs.iter()
                .any(|d| matches!(d.kind, "class" | "struct" | "interface"))
        })
    }

    /// A bare name: the innermost visible definition wins; ties link them all.
    fn named(src: &Chunk, candidates: &[&'a Chunk], name: &str, line: usize) -> Candidates<'a> {
        let go = src.path.extension().is_some_and(|e| e == "go");
        let mut best = Vec::new();
        let mut score = 0;

        for &dst in candidates {
            let same = src.same_file(dst);
            let local = same
                && src.start_line <= dst.start_line
                && src.end_line >= dst.end_line
                && src.id != dst.id;
            if local && dst.scope.arrow && dst.start_line > line {
                continue;
            }
            if !local && src.scope.shadowed(name) {
                continue;
            }
            if !local && dst.parent.is_some() && dst.scope.owner.is_none() && dst.id != src.id {
                continue;
            }
            if go
                && src.path.parent().map(Path::as_os_str) != dst.path.parent().map(Path::as_os_str)
            {
                continue;
            }

            let rank = if local {
                4
            } else if same && dst.scope.owner.is_some() && dst.scope.owner == src.scope.owner {
                3
            } else if same {
                2
            } else {
                1
            };

            if rank > score {
                score = rank;
                best.clear();
            }
            if rank == score {
                best.push(dst);
            }
        }

        Candidates::of(best, score > 1)
    }
}
