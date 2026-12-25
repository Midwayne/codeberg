use super::{Parsed, Text};
use crate::index::{graph, Chunk};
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
        name = child;
    }

    Some((kind, name))
}

pub(super) fn collect(source: &Text, root: Node, graph: bool) -> Parsed {
    let name = source
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let mut file = source.chunk("file", &name, 0..0, 0..=0);
    let mut parsed = Parsed::default();
    let mut scopes: Vec<(usize, usize)> = Vec::new();
    let mut cursor = root.walk();

    loop {
        let node = cursor.node();

        while scopes
            .last()
            .is_some_and(|&(end, _)| node.start_byte() >= end)
        {
            scopes.pop();
        }

        let parent = scopes.last().map(|&(_, index)| index);

        if graph {
            parsed.imports.observe(node, source.data, source.ext);
            let owner = parent.map(|index| &mut parsed.chunks[index]);
            observe(source, node, owner, &mut file);
        }

        if let Some((kind, name)) = definition(node) {
            let lines = node.start_position().row + 1..=node.end_position().row + 1;
            let mut chunk = source.chunk(
                kind,
                &source.data[name.byte_range()],
                node.byte_range(),
                lines,
            );
            chunk.parent = parent;
            chunk.scope = graph::resolve::Scope::new(
                node,
                source.data,
                parent.map(|index| &parsed.chunks[index]),
            );
            chunk.uses.extend(graph::uses::owner(node, source.data));

            scopes.push((node.end_byte(), parsed.chunks.len()));
            parsed.chunks.push(chunk);
        }

        if cursor.goto_first_child() {
            continue;
        }

        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                parsed.file = Some(file);
                return parsed;
            }
        }
    }
}

fn observe(source: &Text, node: Node, owner: Option<&mut Chunk>, file: &mut Chunk) {
    let data = source.data;
    let ext = source.ext;

    if let Some(owner) = owner {
        owner.scope.observe(node, data, ext);
        owner.uses.extend(graph::uses::usage(node, data, ext));
        owner.calls.extend(graph::call(node, data));
        return;
    }

    let initializer = node.parent().is_some_and(|parent| {
        parent.kind() == "variable_declarator" && parent.child_by_field_name("value") == Some(node)
    });

    if initializer {
        file.uses.extend(graph::uses::usage(node, data, ext));
    }
}
