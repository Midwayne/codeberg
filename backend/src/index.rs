use super::*;
use std::path::Path;
use tree_sitter::{Language, Node, Parser};

pub struct Index(Vec<Chunk>);

#[derive(Serialize)]
struct Chunk {
    id: u64,
    repo: String,
    path: PathBuf,
    symbol: String,
    kind: &'static str,
    start_line: usize,
    end_line: usize,
    #[serde(skip)]
    body: String,
}

impl Index {
    pub fn new(repos: &[Repo]) -> std::io::Result<Self> {
        let mut chunks = Vec::new();
        let mut parsers = HashMap::new();
        for repo in repos {
            for entry in files::walk(&repo.root, repos, None).flatten() {
                let path = entry.path();
                let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Some(language) = language(ext) else {
                    continue;
                };
                let Ok(data) = files::read(path) else {
                    continue;
                };
                let parser = parsers.entry(ext.to_owned()).or_insert_with(Parser::new);
                parser
                    .set_language(&language)
                    .map_err(std::io::Error::other)?;
                if let Some(tree) = parser.parse(&data, None) {
                    let rel = path.strip_prefix(&repo.root).unwrap();
                    collect(&mut chunks, repo, rel, &data, tree.root_node());
                }
            }
        }
        Ok(Self(chunks))
    }

    pub fn count(&self, key: &str) -> usize {
        self.0.iter().filter(|c| c.repo == key).count()
    }

    pub fn query(&self, name: &str, a: &Value) -> Result<Value> {
        let repo = string(a, "repo");
        let symbol = string(a, "name");
        let kind = string(a, "kind");
        let mut hits = Vec::new();
        for c in &self.0 {
            if !repo.is_empty() && c.repo != repo {
                continue;
            }
            if !kind.is_empty() && kind != c.kind && !(name == "search_graph" && kind == "symbol") {
                continue;
            }
            match name{
 "get_chunk" if a["id"]==c.id=>{
 let mut value=c.hit();
 value.as_object_mut().unwrap().remove("score");
 value["body"]=json!(c.body);
 value["truncated"]=json!(false);
 return Ok(value)
 }
 "file_outline" if c.path==Path::new(string(a,"path"))=>hits.push(c.hit()),
 "find_symbol" if c.symbol.eq_ignore_ascii_case(symbol)=>hits.push(c.hit()),
 "search_graph" if c.symbol==symbol&&c.path.starts_with(string(a,"path_prefix"))=>{
 hits.push(json!({"repo":c.repo,"id":c.id,"path":c.path,"name":c.symbol,"qname":c.symbol,"kind":c.kind,"start_line":c.start_line,"end_line":c.end_line}))
 }
 _=>{}
 }
            if name != "file_outline" && hits.len() >= number(a, "limit", 20) {
                break;
            }
        }
        if name == "get_chunk" {
            return Err(MISSING);
        }
        Ok(Value::Array(hits))
    }
}

impl Chunk {
    fn hit(&self) -> Value {
        let mut v = json!(self);
        v["score"] = json!(1.0);
        v["snippet"] = json!(self.body.chars().take(256).collect::<String>());
        v
    }
}

fn language(ext: &str) -> Option<Language> {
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

fn definition(node: Node) -> Option<(&'static str, Node<'_>)> {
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
            if matches!(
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

fn collect(chunks: &mut Vec<Chunk>, repo: &Repo, path: &Path, data: &str, root: Node) {
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if let Some((kind, name)) = definition(node) {
            chunks.push(Chunk {
                id: chunks.len() as u64 + 1,
                repo: repo.key.clone(),
                path: path.into(),
                symbol: data[name.byte_range()].into(),
                kind,
                start_line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                body: data[node.byte_range()].into(),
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
