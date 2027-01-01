use super::{summaries, Candidate, Metadata};
use crate::session_files::{lock_session_directory, sqlite_database, sqlite_snapshot};
use crate::session_metadata;
use rusqlite::Connection;
use serde_json::Value;
use std::path::Path;

/// Never create a database or initialize the worker schema on a read.
pub fn sqlite_rows(dir: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let db = sqlite_database(dir)?;
    Ok(summaries(selected_rows(&db, "")?))
}

pub(crate) fn selected_rows(
    db: &Connection,
    query: &str,
) -> Result<Vec<Candidate>, Box<dyn std::error::Error>> {
    let mut rows = Vec::new();

    for value in session_metadata(db, query)? {
        let meta: Metadata = serde_json::from_value(value)?;
        rows.push(meta.candidate().ok_or("missing turn count")?);
    }

    Ok(rows)
}

/// SQLite has no version-bound sidecar. Each linked run needs verification.
pub fn sqlite_recovery(dir: &Path) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
    let _gate = lock_session_directory(dir)?;

    let db = sqlite_snapshot(dir)?;
    let mut pending = Vec::new();

    for value in session_metadata(&db, "")? {
        let meta: Metadata = serde_json::from_value(value)?;
        if let Some(run) = meta.pending_run(None)? {
            pending.push(run);
        }
    }

    Ok(pending)
}
