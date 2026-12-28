use super::Metadata;
use crate::session_metadata;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Never create a database or initialize the worker schema on a read.
pub fn sqlite_rows(dir: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err("expected a session directory".into());
    }

    for entry in fs::read_dir(dir)? {
        if entry?.path().extension().is_some_and(|ext| ext == "json") {
            return Err("mixed session stores".into());
        }
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db = Connection::open_with_flags(dir.join("sessions.sqlite"), flags)?;
    let mut rows = Vec::new();

    for value in session_metadata(&db, "")? {
        let meta: Metadata = serde_json::from_value(value)?;
        rows.push(meta.summary().ok_or("missing turn count")?);
    }

    Ok(Value::Array(rows))
}
