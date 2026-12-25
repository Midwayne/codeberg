use super::{chunk_kind, Chunk, Index, Kind};
use crate::api::{number, string, Result, MISSING};
use serde_json::{json, Value};
use std::path::Path;

const SNIPPET_BYTES: usize = 399;
const MAX_BODY_BYTES: usize = 64 * 1024;
const OUTLINE_LIMIT: usize = 256;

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

impl Index {
    /// Chunks in one repository, for `/health`. A source's chunks share
    /// its repository, so this counts per file rather than per chunk.
    pub fn count(&self, key: &str) -> usize {
        self.files
            .values()
            .filter(|source| {
                source
                    .chunks
                    .first()
                    .is_some_and(|chunk| *chunk.repo == *key)
            })
            .map(|source| source.chunks.len())
            .sum()
    }

    pub fn query(&self, name: &str, args: &Value) -> Result<Value> {
        let repo = string(args, "repo");
        let kind = NodeKind::parse(string(args, "kind"));
        let wanted =
            |chunk: &&Chunk| (repo.is_empty() || *chunk.repo == *repo) && kind.matches(chunk.kind);

        let lookup = self.lookup();
        let symbol = string(args, "name");
        let limit = number(args, "limit", 20).min(64);

        let hits: Vec<_> = match name {
            "get_chunk" => return self.chunk_detail(args, repo),
            "file_outline" => return self.outline(args, &wanted),
            "find_symbol" => {
                let needle = symbol.to_ascii_lowercase();
                lookup
                    .matching(&needle)
                    .filter(wanted)
                    .take(limit)
                    .map(Chunk::hit)
                    .collect()
            }
            "search_graph" => {
                let prefix = Path::new(string(args, "path_prefix"));
                lookup
                    .named(symbol)
                    .filter(wanted)
                    .filter(|chunk| chunk.is_graph_node() && chunk.path.starts_with(prefix))
                    .take(limit)
                    .map(Chunk::graph_node)
                    .collect()
            }
            _ => Vec::new(),
        };

        Ok(Value::Array(hits))
    }

    fn chunk_detail(&self, args: &Value, repo: &str) -> Result<Value> {
        let id = &args["id"];

        id.as_u64()
            .and_then(|id| self.lookup().chunk(id))
            .filter(|chunk| repo.is_empty() || *chunk.repo == *repo)
            .map(Chunk::detail)
            .ok_or_else(|| {
                MISSING.with(format!(
                    "no chunk with id {id}; it may have been re-indexed"
                ))
            })
    }

    fn outline(&self, args: &Value, wanted: &impl Fn(&&Chunk) -> bool) -> Result<Value> {
        let path = string(args, "path");

        let hits: Vec<_> = self
            .lookup()
            .outline(Path::new(path))
            .filter(wanted)
            .take(OUTLINE_LIMIT)
            .map(Chunk::hit)
            .collect();

        if hits.is_empty() {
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
        summary["snippet"] = json!(truncate(self.body(), SNIPPET_BYTES));

        summary
    }

    fn detail(&self) -> Value {
        let mut detail = self.summary();
        detail["body"] = json!(truncate(self.body(), MAX_BODY_BYTES));
        detail["truncated"] = json!(self.body().len() > MAX_BODY_BYTES);

        detail
    }

    pub(super) fn hit(&self) -> Value {
        let mut hit = self.summary();
        hit["score"] = json!(1.0);

        hit
    }
}
