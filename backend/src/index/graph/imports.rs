//! Extract import bindings from syntax before resolving them against the snapshot.

mod link;
mod providers;
mod rust;
mod targets;

use crate::index::Chunk;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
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
    // Local name to imported name. Empty imports every name.
    aliases: HashMap<String, String>,
    namespace: Option<String>,
}

fn literal(text: &str) -> Option<&str> {
    let start = text.find(['\'', '"', '`'])?;
    let rest = &text[start + 1..];
    let end = rest.find(text.as_bytes()[start] as char)?;

    Some(&rest[..end])
}

fn aliases(names: &str, separator: &str) -> HashMap<String, String> {
    names
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty() && *item != "*")
        .map(|item| {
            let (name, alias) = item.split_once(separator).unwrap_or((item, item));

            (alias.trim().to_owned(), name.trim().to_owned())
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

    /// One node per distinct module. Linking keeps those that name no file.
    pub(in crate::index) fn modules(&self, file: &Chunk) -> Vec<Chunk> {
        let mut seen = std::collections::HashSet::new();

        self.entries
            .iter()
            .filter(|import| seen.insert(import.module.as_str()))
            .map(|import| Chunk {
                id: 0,
                repo: file.repo.clone(),
                path: Arc::from(Path::new("")),
                symbol: import.module.clone(),
                kind: "module",
                start_line: 0,
                end_line: 0,
                range: 0..0,
                text: Default::default(),
                key: Default::default(),
                calls: Vec::new(),
                scope: Default::default(),
                uses: Vec::new(),
                parent: None,
                occurrence: 0,
            })
            .collect()
    }
}

impl Import {
    fn parse(node: Node, data: &str, text: &str, ext: &str) -> Option<Self> {
        let mut bindings = HashMap::new();

        let module = match node.kind() {
            "import_spec" | "preproc_include" => literal(text)?,
            "import_statement" if matches!(ext, "js" | "ts" | "tsx") => {
                if let Some((names, _)) = text
                    .split_once('{')
                    .and_then(|(_, rest)| rest.split_once('}'))
                {
                    bindings = aliases(names, " as ");
                }

                literal(text)?
            }
            "import_statement" if ext == "py" => {
                let first = text.trim_start_matches("import ").split(',').next()?;
                let (module, alias) = first.split_once(" as ").unwrap_or((first, ""));
                let alias = alias.trim();
                let short = module.trim().rsplit('.').next()?;

                return Some(Self {
                    module: module.trim().to_owned(),
                    line: node.start_position().row + 1,
                    aliases: HashMap::new(),
                    namespace: Some(if alias.is_empty() { short } else { alias }.to_owned()),
                });
            }
            "import_from_statement" => {
                let (module, names) = text.trim_start_matches("from ").split_once(" import ")?;
                bindings = aliases(names.trim_matches(['(', ')', ' ', '\n']), " as ");

                module
            }
            "import_declaration" | "import" | "import_header" if matches!(ext, "kt" | "java") => {
                text.trim_start_matches("import ").trim_end_matches(';')
            }
            "use_declaration" => return rust::parse(node, data),
            "call" if ext == "rb" && text.starts_with("require_relative ") => literal(text)?,
            _ => return None,
        };

        let namespace = match ext {
            "go" => node
                .child_by_field_name("name")
                .map(|name| &data[name.byte_range()])
                .or_else(|| module.rsplit('/').next()),
            "ts" | "tsx" | "js" => text
                .split_once("* as ")
                .and_then(|(_, rest)| rest.split_whitespace().next()),
            _ => None,
        };

        Some(Self {
            module: module.trim().to_owned(),
            line: node.start_position().row + 1,
            aliases: bindings,
            namespace: namespace.map(str::to_owned),
        })
    }
}
