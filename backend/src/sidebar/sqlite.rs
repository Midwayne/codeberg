use super::Metadata;
use crate::session_files::sqlite_database;
use crate::session_metadata;
use serde_json::Value;
use std::path::Path;

/// Never create a database or initialize the worker schema on a read.
pub fn sqlite_rows(dir: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let db = sqlite_database(dir)?;
    let mut rows = Vec::new();

    for value in session_metadata(&db, "")? {
        let meta: Metadata = serde_json::from_value(value)?;
        rows.push(meta.summary().ok_or("missing turn count")?);
    }

    Ok(Value::Array(rows))
}
