use super::uses;
use crate::index::Chunk;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

// A declaration with no inferred type still shadows an outer binding.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::index) struct Scope {
    bindings: HashMap<String, String>,
    owner: Option<String>,
    arrow: bool,
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
        .filter(|s| !s.is_empty())
}

impl Scope {
    pub(in crate::index) fn new(node: Node, data: &str, parent: Option<&Chunk>) -> Self {
        let arrow = node.kind() == "variable_declarator";
        let owner = parent
            .and_then(|p| match p.kind {
                "class" | "struct" | "interface" => Some(p.symbol.clone()),
                _ if arrow => p.scope.owner.clone(),
                _ => None,
            })
            .or_else(|| uses::owner(node, data).map(|u| u.name));
        Self {
            owner,
            arrow,
            ..Default::default()
        }
    }
    pub(in crate::index) fn observe(&mut self, n: Node, data: &str, ext: &str) {
        let text = &data[n.byte_range()];
        let field = |key: &str| n.child_by_field_name(key).map(|v| &data[v.byte_range()]);
        match n.kind() {
            "parameter_declaration" if ext == "go" => {
                let Some(ty) = field("type") else { return };
                let name = words(ty).next().unwrap_or("");
                for arg in words(text.strip_suffix(ty).unwrap_or("")) {
                    self.bindings.insert(arg.into(), name.into());
                }
            }
            "parameter_declaration" if matches!(ext, "c" | "h") => {
                if let Some(decl) = field("declarator") {
                    if let Some(name) = words(decl).next() {
                        self.bindings.insert(name.into(), String::new());
                    }
                }
            }
            "required_parameter" | "optional_parameter" | "parameter" | "formal_parameter"
            | "typed_parameter" => {
                let mut parts = words(text);
                let Some(first) = parts.next() else { return };
                let next = parts.next().unwrap_or("");
                let (name, ty) = if ext == "java" {
                    (
                        field("name").unwrap_or(next),
                        field("type").unwrap_or(first),
                    )
                } else {
                    (first, next)
                };
                self.bindings.insert(name.into(), ty.into());
            }
            "identifier"
                if n.parent().is_some_and(|p| {
                    matches!(
                        p.kind(),
                        "parameters" | "formal_parameters" | "method_parameters"
                    )
                }) =>
            {
                self.bindings.insert(text.into(), String::new());
            }
            "variable_declarator" | "assignment" => {
                let Some(name) = field("name").or_else(|| field("left")) else {
                    return;
                };
                let val = field("value").or_else(|| field("right")).unwrap_or("");
                let ty = field("type")
                    .and_then(|v| words(v).next())
                    .or_else(|| val.strip_prefix("new ").and_then(|v| words(v).next()))
                    .or_else(|| val.strip_suffix(".new"))
                    .unwrap_or("");
                self.bindings.insert(name.into(), ty.into());
            }
            _ => {}
        }
    }
    pub(super) fn shadowed(&self, symbol: &str) -> bool {
        self.bindings.contains_key(symbol)
    }
}

type Defs<'a> = HashMap<(&'a str, &'a str), Vec<&'a Chunk>>;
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
                parents.insert((node.repo.as_str(), node.symbol.as_str()), u.name.as_str());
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
    ) -> Option<&'a Chunk> {
        let candidates = self.defs.get(&(src.repo.as_str(), name))?;
        if let Some(receiver) = receiver {
            let mut ty = match receiver {
                "this" | "self" => src.scope.owner.as_deref()?,
                r => src.scope.bindings.get(r).map(String::as_str).unwrap_or(r),
            };
            let mut visited = HashSet::new();
            while !ty.is_empty() && visited.insert(ty) {
                let mut local = candidates
                    .iter()
                    .copied()
                    .filter(|d| d.path == src.path && d.scope.owner.as_deref() == Some(ty));
                if let Some(first) = local.next() {
                    return local.next().is_none().then_some(first);
                }
                let mut methods = candidates
                    .iter()
                    .copied()
                    .filter(|d| d.scope.owner.as_deref() == Some(ty));
                if let Some(first) = methods.next() {
                    return methods.next().is_none().then_some(first);
                }
                ty = *self.parents.get(&(src.repo.as_str(), ty))?;
            }
            return None;
        }
        let go = src.path.extension().is_some_and(|e| e == "go");
        let mut best = None;
        let mut score = 0;
        let mut tied = false;
        for &dst in candidates {
            let same = src.path == dst.path;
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
            if go && src.path.parent() != dst.path.parent() {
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
                best = Some(dst);
                tied = false
            } else if rank == score {
                tied = true
            }
        }
        best.filter(|_| !tied)
    }
}
