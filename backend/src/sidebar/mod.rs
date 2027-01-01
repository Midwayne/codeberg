//! Read-only sidebar comparison. Callers supply an already selected project store.
mod json_store;
mod sqlite;
mod turns;

pub(crate) use json_store::json_candidates;
pub use json_store::{json_recovery, json_rows};
pub(crate) use sqlite::selected_rows;
pub use sqlite::{sqlite_recovery, sqlite_rows};

use crate::session_files::valid_id;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    id: String,
    title: String,
    updated_at: i64,
    server_run_id: Option<String>,
    turns: Option<usize>,
    pinned: Option<bool>,
    pinned_message_ids: Option<HashSet<String>>,
    archived: Option<bool>,
    parent_id: Option<String>,
    read_at: Option<i64>,
    responded_at: Option<i64>,
    #[serde(default, deserialize_with = "turns::count")]
    messages: Option<usize>,
}

pub(crate) struct Candidate {
    pub summary: Value,
    pub pins: HashSet<String>,
}

fn summaries(rows: Vec<Candidate>) -> Value {
    Value::Array(rows.into_iter().map(|row| row.summary).collect())
}

impl Metadata {
    fn pending_run(self, saved_run_id: Option<&str>) -> io::Result<Option<(String, String)>> {
        let Some(run) = self.server_run_id else {
            return Ok(None);
        };
        if !valid_id(&self.id) || !valid_id(&run) {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok((saved_run_id != Some(run.as_str())).then_some((self.id, run)))
    }

    fn candidate(self) -> Option<Candidate> {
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

        Some(Candidate {
            summary: row,
            pins: self.pinned_message_ids.unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::{json_recovery, sqlite_recovery};
    use crate::session_files::lock_session_directory;
    use std::io::ErrorKind;
    use tempfile::tempdir;

    #[test]
    fn admission_excludes_both_recovery_formats_before_store_access() {
        let project = tempdir().unwrap();
        let other = tempdir().unwrap();

        let admission = lock_session_directory(project.path()).unwrap();

        assert!(json_recovery(other.path()).unwrap().is_empty());
        let error = json_recovery(project.path()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::WouldBlock);

        let error = sqlite_recovery(project.path()).unwrap_err();
        let error = error.downcast_ref::<std::io::Error>().unwrap();
        assert_eq!(error.kind(), ErrorKind::WouldBlock);

        drop(admission);
        assert!(sqlite_recovery(project.path()).is_err());
        assert!(json_recovery(project.path()).unwrap().is_empty());
        let _ = lock_session_directory(project.path()).unwrap();
    }
}
