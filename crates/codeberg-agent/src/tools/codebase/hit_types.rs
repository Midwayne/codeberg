//! Normalized search hit struct shared across `search_code` and `search_bundle`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Normalized code search hit shared by `search_code` and `search_bundle`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub id: u64,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,

    pub path: String,
    pub symbol: String,
    pub start_line: u64,
    pub end_line: u64,
    pub score: f64,
    pub snippet: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

impl SearchHit {
    /// Returns the stable deduplication key matching `agent/src/core/types.ts`.
    pub fn chunk_key(&self) -> String {
        let repo = self.repo.as_deref().unwrap_or_default();

        if self.id > 0 {
            return format!("{repo}#{}", self.id);
        }

        format!("{repo}@{}:{}", self.path, self.start_line)
    }

    /// Formats the compact `start-end` line range string.
    pub fn line_range(&self) -> String {
        format!("{}-{}", self.start_line, self.end_line)
    }

    /// Serializes this hit into the compact `search_code` output shape.
    pub fn to_compact_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("id".to_owned(), json!(self.id));

        if let Some(repo) = &self.repo {
            obj.insert("repo".to_owned(), json!(repo));
        }

        obj.insert("path".to_owned(), json!(self.path));
        obj.insert("symbol".to_owned(), json!(self.symbol));
        obj.insert("lines".to_owned(), json!(self.line_range()));
        obj.insert("score".to_owned(), json!(self.score));
        obj.insert("snippet".to_owned(), json!(self.snippet));

        if let Some(body) = &self.body {
            obj.insert("body".to_owned(), json!(body));
            obj.insert(
                "truncated".to_owned(),
                json!(self.truncated.unwrap_or(false)),
            );
        }

        Value::Object(obj)
    }
}
