use super::uses;
use crate::index::Chunk;
use std::collections::HashMap;
use tree_sitter::Node;

// A declaration with no inferred type still shadows an outer binding.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::index) struct Scope {
    pub(super) bindings: HashMap<String, String>,
    pub(super) owner: Option<String>,
    pub(super) arrow: bool,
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
