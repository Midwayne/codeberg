use crate::index::{graph, Chunk};
use crate::workspace::Repo;
use std::path::Path;
use std::sync::Arc;
use tree_sitter::{Language, Node};

pub(super) fn language(ext: &str) -> Option<Language> {
    Some(
        match ext {
            "go" => tree_sitter_go::LANGUAGE,
            "py" => tree_sitter_python::LANGUAGE,
            "rs" => tree_sitter_rust::LANGUAGE,
            "js" | "jsx" | "mjs" | "cjs" => tree_sitter_javascript::LANGUAGE,
            "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
            "tsx" => tree_sitter_typescript::LANGUAGE_TSX,
            "c" | "h" => tree_sitter_c::LANGUAGE,
            "java" => tree_sitter_java::LANGUAGE,
            "rb" => tree_sitter_ruby::LANGUAGE,
            "kt" | "kts" => tree_sitter_kotlin_ng::LANGUAGE,
            _ => return None,
        }
        .into(),
    )
}

fn definition(node: Node<'_>) -> Option<(&'static str, Node<'_>)> {
    let kind = match node.kind() {
        "function_definition"
        | "function_declaration"
        | "function_item"
        | "generator_function_declaration" => "function",
        "method"
        | "singleton_method"
        | "method_definition"
        | "method_declaration"
        | "constructor_declaration" => "method",
        "class_declaration" | "class_definition" | "class" | "enum_item" => "class",
        "struct_item" | "struct_specifier" => "struct",
        "trait_item" | "interface_declaration" => "interface",
        "type_spec" => match node.child_by_field_name("type")?.kind() {
            "struct_type" => "struct",
            "interface_type" => "interface",
            _ => return None,
        },
        "variable_declarator"
            if node
                .parent()
                .and_then(|p| p.parent())
                .is_some_and(|p| matches!(p.kind(), "program" | "export_statement"))
                && matches!(
                    node.child_by_field_name("value")?.kind(),
                    "arrow_function" | "function_expression"
                ) =>
        {
            "function"
        }
        _ => return None,
    };
    let mut name = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("declarator"))
        .or_else(|| {
            let mut cursor = node.walk();
            let found = node
                .named_children(&mut cursor)
                .find(|n| n.kind() == "identifier");
            found
        })?;
    while let Some(child) = name.child_by_field_name("declarator") {
        name = child
    }
    Some((kind, name))
}

pub(super) fn collect(
    chunks: &mut Vec<Chunk>,
    repo: &Repo,
    path: &Path,
    data: &str,
    root: Node,
    imports: &mut graph::imports::Imports,
    (top_level, graph): (&mut Vec<graph::uses::Usage>, bool),
) {
    let ext = path.extension().unwrap().to_str().unwrap();
    let mut cursor = root.walk();
    let mut scopes = vec![];
    loop {
        let node = cursor.node();
        if graph {
            imports.observe(node, data, ext)
        }
        while scopes
            .last()
            .is_some_and(|&(end, _)| node.start_byte() >= end)
        {
            scopes.pop();
        }
        if let Some((_, parent)) = scopes.last().copied().filter(|_| graph) {
            let owner: &mut Chunk = &mut chunks[parent];
            owner.scope.observe(node, data, ext);
            if let Some(usage) = graph::uses::usage(node, data, ext) {
                let owner: &mut Chunk = &mut chunks[parent];
                owner.uses.push(usage);
            }
            if let Some(call) = graph::call(node, data) {
                let owner: &mut Chunk = &mut chunks[parent];
                owner.calls.push(call);
            }
        }
        if graph
            && scopes.is_empty()
            && node.parent().is_some_and(|p| {
                p.kind() == "variable_declarator" && p.child_by_field_name("value") == Some(node)
            })
        {
            if let Some(usage) = graph::uses::usage(node, data, ext) {
                top_level.push(usage)
            }
        }
        if let Some((kind, name)) = definition(node) {
            let parent = scopes.last().map(|&(_, index)| index);
            scopes.push((node.end_byte(), chunks.len()));
            chunks.push(Chunk {
                id: 0,
                repo: repo.key.clone(),
                path: path.into(),
                symbol: data[name.byte_range()].into(),
                kind,
                start_line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                range: node.byte_range(),
                body: data[node.byte_range()].into(),
                vector: Arc::default(),
                calls: vec![],
                scope: graph::resolve::Scope::new(node, data, parent.map(|i| &chunks[i])),
                uses: graph::uses::owner(node, data).into_iter().collect(),
                parent,
                occurrence: 0,
            });
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}
