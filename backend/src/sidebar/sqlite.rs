use super::{summaries, Candidate, Metadata};
use crate::session_files::sqlite_database;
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
