//! Read-only sidebar comparison. Callers supply an already selected project store.
mod json_store;
mod sqlite;
mod turns;

pub use json_store::json_rows;
pub(crate) use sqlite::selected_rows;
pub use sqlite::sqlite_rows;

use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    id: String,
    title: String,
    updated_at: i64,
    turns: Option<usize>,
    pinned: Option<bool>,
    archived: Option<bool>,
    parent_id: Option<String>,
    read_at: Option<i64>,
    responded_at: Option<i64>,
    #[serde(default, deserialize_with = "turns::count")]
    messages: Option<usize>,
}

impl Metadata {
    fn summary(self) -> Option<Value> {
        let mut row = json!({
            "id": self.id,
            "title": self.title,
            "updatedAt": self.updated_at,
            "turns": self.turns?,
            "pinned": self.pinned.unwrap_or(false),
            "archived": self.archived.unwrap_or(false),
        });

        if let Some(parent) = self.parent_id.filter(|id| !id.is_empty()) {
            row["parentId"] = json!(parent);
        }
        if self.responded_at.unwrap_or_default() > self.read_at.unwrap_or_default() {
            row["unread"] = Value::Bool(true);
        }

        Some(row)
    }
}
