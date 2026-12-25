//! Extract import bindings from syntax before resolving them against the snapshot.

mod link;
mod providers;

use std::collections::HashMap;
use tree_sitter::Node;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::index) struct Imports {
    package: String,
    entries: Vec<Import>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Import {
    module: String,
    line: usize,
    aliases: HashMap<String, String>,
    namespace: Option<String>,
}

fn literal(text: &str) -> Option<&str> {
    let start = text.find(['\'', '"', '`'])?;
    let rest = &text[start + 1..];
    let end = rest.find(text.as_bytes()[start] as char)?;

    Some(&rest[..end])
}

fn aliases(names: &str) -> HashMap<String, String> {
    names
        .split(',')
        .map(str::trim)
        .map(|item| {
            let (name, alias) = item.split_once(" as ").unwrap_or((item, item));

            (alias.to_owned(), name.to_owned())
        })
        .collect()
}

impl Imports {
    pub(in crate::index) fn observe(&mut self, node: Node, data: &str, ext: &str) {
        let text = &data[node.byte_range()];

        if matches!(
            node.kind(),
            "package_declaration" | "package_header" | "package_clause"
        ) {
            self.package = text
                .trim_start_matches("package")
                .trim()
                .trim_end_matches(';')
                .into();
            return;
        }

        if let Some(import) = Import::parse(node, data, text, ext) {
            self.entries.push(import);
        }
    }
}

impl Import {
    fn parse(node: Node, data: &str, text: &str, ext: &str) -> Option<Self> {
        let mut bindings = HashMap::new();

        let module = match node.kind() {
            "import_spec" | "preproc_include" => literal(text)?,
            "import_statement" if matches!(ext, "js" | "jsx" | "ts" | "tsx" | "mjs") => {
                if let Some((names, _)) = text
                    .split_once('{')
                    .and_then(|(_, rest)| rest.split_once('}'))
                {
                    bindings = aliases(names);
                }

                literal(text)?
            }
            "import_from_statement" => {
                let (module, names) = text.trim_start_matches("from ").split_once(" import ")?;
                bindings = aliases(names);

                module
            }
            "import_declaration" | "import" | "import_header"
                if matches!(ext, "kt" | "kts" | "java") =>
            {
                text.trim_start_matches("import ").trim_end_matches(';')
            }
            "use_declaration" => text.trim_start_matches("use ").split_once("::")?.0,
            "call" if ext == "rb" && text.starts_with("require_relative ") => literal(text)?,
            _ => return None,
        };

        let namespace = match ext {
            "go" => node
                .child_by_field_name("name")
                .map(|name| &data[name.byte_range()])
                .or_else(|| module.rsplit('/').next()),
            "ts" | "tsx" | "js" | "jsx" => text
                .split_once("* as ")
                .and_then(|(_, rest)| rest.split_whitespace().next()),
            _ => None,
        };

        Some(Self {
            module: module.to_owned(),
            line: node.start_position().row + 1,
            aliases: bindings,
            namespace: namespace.map(str::to_owned),
        })
    }
}
