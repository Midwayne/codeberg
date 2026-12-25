use super::{chunk_kind, Chunk, Index, Kind};
use crate::api::{number, string, Result, MISSING};
use serde_json::{json, Value};
use std::path::Path;

const SNIPPET_BYTES: usize = 399;
const MAX_BODY_BYTES: usize = 64 * 1024;

/// A search_graph kind: a node category, `symbol` for any code symbol, or
/// no filter when empty or unknown.
enum NodeKind {
    Any,
    Symbol,
    Only(Kind),
}

impl NodeKind {
    fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("symbol") {
            return Self::Symbol;
        }

        match chunk_kind(value) {
            Some(kind) => Self::Only(kind),
            None if value.eq_ignore_ascii_case("file") => Self::Only("file"),
            None => Self::Any,
        }
    }

    fn matches(&self, kind: Kind) -> bool {
        match self {
            Self::Any => true,
            Self::Symbol => kind != "file",
            Self::Only(only) => *only == kind,
        }
    }
}

fn truncate(text: &str, bytes: usize) -> &str {
    &text[..text.floor_char_boundary(bytes.min(text.len()))]
}

enum Lookup<'a> {
    Outline(&'a Path),
    Symbol(String),
    Graph { name: &'a str, prefix: &'a Path },
}

impl Lookup<'_> {
    fn hit(&self, chunk: &Chunk) -> Option<Value> {
        match self {
            Self::Outline(path) if chunk.path == *path => Some(chunk.hit()),
            Self::Symbol(needle) => {
                let matches =
                    !needle.is_empty() && chunk.symbol.to_ascii_lowercase().contains(needle);
                matches.then(|| chunk.hit())
            }
            Self::Graph { name, prefix } => {
                let matches = chunk.is_graph_node()
                    && chunk.symbol == *name
                    && chunk.path.starts_with(prefix);
                matches.then(|| chunk.graph_node())
            }
            _ => None,
        }
    }
}

impl Index {
    pub fn count(&self, key: &str) -> usize {
        self.chunks().filter(|chunk| chunk.repo == key).count()
    }

    pub fn query(&self, name: &str, args: &Value) -> Result<Value> {
        let repo = string(args, "repo");
        let graph = name == "search_graph";
        let kind = NodeKind::parse(string(args, "kind"));
        let mut candidates = self
            .files
            .values()
            .flat_map(|source| {
                let file = source.file.iter().filter(|_| graph);
                file.chain(&source.chunks)
            })
            .filter(|chunk| repo.is_empty() || chunk.repo == repo)
            .filter(|chunk| kind.matches(chunk.kind));

        if name == "get_chunk" {
            let id = &args["id"];
            return candidates
                .find(|chunk| *id == chunk.id)
                .map(Chunk::detail)
                .ok_or_else(|| {
                    MISSING.with(format!(
                        "no chunk with id {id}; it may have been re-indexed"
                    ))
                });
        }

        let symbol = string(args, "name");
        let requested = number(args, "limit", 20).min(64);
        let (lookup, limit) = match name {
            "file_outline" => (Lookup::Outline(Path::new(string(args, "path"))), 256),
            "find_symbol" => (Lookup::Symbol(symbol.to_ascii_lowercase()), requested),
            "search_graph" => {
                let prefix = Path::new(string(args, "path_prefix"));
                (
                    Lookup::Graph {
                        name: symbol,
                        prefix,
                    },
                    requested,
                )
            }
            _ => return Ok(Value::Array(Vec::new())),
        };

        let hits: Vec<_> = candidates
            .filter_map(|chunk| lookup.hit(chunk))
            .take(limit)
            .collect();

        if name == "file_outline" && hits.is_empty() {
            let path = string(args, "path");
            return Err(MISSING.with(format!("no indexed symbols in {path}; use read_file")));
        }

        Ok(Value::Array(hits))
    }
}

impl Chunk {
    pub(super) fn is_graph_node(&self) -> bool {
        !matches!(self.kind, "section" | "key" | "window")
    }

    fn metadata(&self) -> Value {
        json!({
            "id": self.id,
            "repo": self.repo,
            "path": self.path,
            "kind": self.kind,
            "start_line": self.start_line,
            "end_line": self.end_line,
        })
    }

    pub(super) fn graph_node(&self) -> Value {
        let mut node = self.metadata();
        node["name"] = json!(self.symbol);
        node["qname"] = self.qualified_name();

        node
    }

    fn qualified_name(&self) -> Value {
        if self.kind == "file" {
            return json!(self.path);
        }

        let kind = match self.kind {
            "function" => 1,
            "method" => 2,
            "class" => 3,
            "struct" => 4,
            "interface" => 5,
            _ => 0,
        };

        json!(format!(
            "{}::{kind}::{}#{}",
            self.path.display(),
            self.symbol,
            self.occurrence
        ))
    }

    fn summary(&self) -> Value {
        let mut summary = self.metadata();
        summary["symbol"] = json!(self.symbol);
        summary["snippet"] = json!(truncate(&self.body, SNIPPET_BYTES));

        summary
    }

    fn detail(&self) -> Value {
        let mut detail = self.summary();
        detail["body"] = json!(truncate(&self.body, MAX_BODY_BYTES));
        detail["truncated"] = json!(self.body.len() > MAX_BODY_BYTES);

        detail
    }

    pub(super) fn hit(&self) -> Value {
        let mut hit = self.summary();
        hit["score"] = json!(1.0);

        hit
    }
}
