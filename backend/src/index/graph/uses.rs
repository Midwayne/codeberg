use tree_sitter::Node;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::index) struct Usage {
    #[serde(deserialize_with = "crate::index::snapshot::kind")]
    pub(super) kind: crate::index::Kind,
    pub(super) name: String,
    pub(super) line: usize,
}

fn inherits(n: Node, parent: Node) -> bool {
    let above = parent.parent().map(|p| p.kind());
    match parent.kind() {
        "argument_list" => above == Some("class_definition"),
        "attribute" => {
            parent.child_by_field_name("attribute") == Some(n)
                && above == Some("argument_list")
                && parent
                    .parent()
                    .and_then(|p| p.parent())
                    .is_some_and(|p| p.kind() == "class_definition")
        }
        "class_heritage" | "extends_clause" | "implements_clause" | "superclass" => true,
        "type_list" => above == Some("super_interfaces"),
        "user_type" => {
            above == Some("delegation_specifier")
                || (above == Some("constructor_invocation")
                    && parent
                        .parent()
                        .and_then(|p| p.parent())
                        .is_some_and(|p| p.kind() == "delegation_specifier"))
        }
        _ => false,
    }
}

fn reference(n: Node, parent: Node) -> bool {
    let member = matches!(parent.kind(), "selector_expression" | "member_expression");
    if (!member && matches!(n.kind(), "property_identifier" | "field_identifier"))
        || matches!(parent.kind(), "package_clause" | "type_parameters")
        || ["name", "pattern", "key", "left"]
            .iter()
            .any(|key| parent.child_by_field_name(key) == Some(n))
    {
        return false;
    }
    let expr = if member { parent } else { n };
    !expr.parent().is_some_and(|p| match p.kind() {
        "call_expression" => p.child_by_field_name("function") == Some(expr),
        "new_expression" => p.child_by_field_name("constructor") == Some(expr),
        _ => false,
    })
}

pub(in crate::index) fn usage(n: Node, data: &str, ext: &str) -> Option<Usage> {
    if !matches!(
        n.kind(),
        "identifier"
            | "field_identifier"
            | "type_identifier"
            | "property_identifier"
            | "constant"
            | "simple_identifier"
    ) {
        return None;
    }
    let parent = n.parent()?;
    let kind = if inherits(n, parent) {
        "inherits"
    } else if matches!(ext, "go" | "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx")
        && reference(n, parent)
    {
        "references"
    } else {
        return None;
    };
    Some(Usage {
        kind,
        name: data[n.byte_range()].into(),
        line: n.start_position().row + 1,
    })
}

// Out-of-body methods have a type owner even without lexical nesting.
pub(in crate::index) fn owner(n: Node, data: &str) -> Option<Usage> {
    let ty = match n.kind() {
        "function_item" => {
            let implementation = n.parent()?.parent()?;
            if implementation.kind() != "impl_item" {
                return None;
            }
            implementation.child_by_field_name("type")?
        }
        "method_declaration" => {
            let ty = n
                .child_by_field_name("receiver")?
                .named_child(0)?
                .child_by_field_name("type")?;
            if ty.kind() == "pointer_type" {
                ty.named_child(0)?
            } else {
                ty
            }
        }
        _ => return None,
    };
    if ty.kind() != "type_identifier" {
        return None;
    }
    Some(Usage {
        kind: "contains",
        name: data[ty.byte_range()].into(),
        line: n.start_position().row + 1,
    })
}
