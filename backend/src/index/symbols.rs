use crate::api::{number, string, Result, MISSING};
use crate::index::{Chunk, Index};
use serde_json::{json, Value};
use std::path::Path;

impl Index {
    pub fn count(&self, key: &str) -> usize {
        self.files
            .values()
            .flat_map(|f| &f.chunks)
            .filter(|c| c.repo == key)
            .count()
    }

    pub fn query(&self, name: &str, a: &Value) -> Result<Value> {
        let repo = string(a, "repo");
        let symbol = string(a, "name");
        let kind = string(a, "kind");
        let needle = symbol.to_ascii_lowercase();
        let limit = if name == "file_outline" {
            256
        } else {
            number(a, "limit", 20).min(64)
        };
        let mut hits = Vec::new();
        for c in self.files.values().flat_map(|f| {
            f.file
                .iter()
                .filter(|_| name == "search_graph" && kind != "symbol")
                .chain(&f.chunks)
        }) {
            if !repo.is_empty() && c.repo != repo {
                continue;
            }
            if !kind.is_empty() && kind != c.kind && !(name == "search_graph" && kind == "symbol") {
                continue;
            }
            match name {
                "get_chunk" if a["id"] == c.id => {
                    let mut value = c.hit();
                    value.as_object_mut().unwrap().remove("score");
                    value["body"] = json!(c.body);
                    value["truncated"] = json!(false);
                    return Ok(value);
                }
                "file_outline" if c.path == Path::new(string(a, "path")) => hits.push(c.hit()),
                "find_symbol"
                    if !needle.is_empty() && c.symbol.to_ascii_lowercase().contains(&needle) =>
                {
                    hits.push(c.hit())
                }
                "search_graph"
                    if !matches!(c.kind, "section" | "key" | "window")
                        && c.symbol == symbol
                        && c.path.starts_with(string(a, "path_prefix")) =>
                {
                    hits.push(c.graph_node())
                }
                _ => {}
            }
            if hits.len() >= limit {
                break;
            }
        }
        if name == "get_chunk" || (name == "file_outline" && hits.is_empty()) {
            return Err(MISSING);
        }
        Ok(Value::Array(hits))
    }
}

impl Chunk {
    fn metadata(&self) -> Value {
        json!({
            "id": self.id, "repo": self.repo, "path": self.path,
            "symbol": self.symbol, "kind": self.kind,
            "start_line": self.start_line, "end_line": self.end_line,
        })
    }

    pub(super) fn graph_node(&self) -> Value {
        let mut v = self.metadata();
        v.as_object_mut().unwrap().remove("symbol");
        v["name"] = json!(self.symbol);
        let kind = match self.kind {
            "function" => 1,
            "method" => 2,
            "class" => 3,
            "struct" => 4,
            "interface" => 5,
            _ => 0,
        };
        v["qname"] = if self.kind == "file" {
            json!(self.path)
        } else {
            json!(format!(
                "{}::{kind}::{}#{}",
                self.path.display(),
                self.symbol,
                self.occurrence
            ))
        };
        v
    }

    pub(super) fn hit(&self) -> Value {
        let mut v = self.metadata();
        v["score"] = json!(1.0);
        v["snippet"] = json!(self.body.chars().take(256).collect::<String>());
        v
    }
}
