//! Shared ordered reads for the private worker and read-only comparisons.
use rusqlite::{params, Connection, Transaction};
use serde_json::Value;

pub fn session_metadata(
    db: &Connection,
    query: &str,
) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let mut sql = "SELECT meta FROM chats".to_owned();
    let mut args = Vec::new();
    if !query.is_empty() {
        sql.push_str(
            " WHERE instr(title,?1)>0 OR id IN (SELECT chat FROM messages WHERE instr(folded,?1)>0",
        );
        args.push(query.to_owned());
        if query.chars().count() >= 3 && !query.contains('\0') {
            sql.push_str(" AND rowid IN (SELECT rowid FROM terms WHERE terms MATCH ?2)");
            args.push(format!("\"{}\"", query.replace('"', "\"\"")));
        }
        sql.push(')');
    }
    sql.push_str(" ORDER BY updated DESC,id");
    let mut statement = db.prepare(&sql)?;
    let rows = statement.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(serde_json::from_str::<Value>(&row?)?);
    }
    Ok(out)
}

/// Keep the page and its chat header in the same snapshot. The worker
/// also uses SQLite's unlimited sentinel (-1) for a full transcript.
pub fn message_payloads(
    tx: &Transaction<'_>,
    id: &str,
    offset: i64,
    limit: i64,
) -> rusqlite::Result<Vec<String>> {
    let mut statement =
        tx.prepare("SELECT payload FROM messages WHERE chat=? AND pos>=? ORDER BY pos LIMIT ?")?;
    let rows = statement.query_map(params![id, offset, limit], |row| row.get(0))?;
    rows.collect()
}

#[cfg(unix)]
pub(crate) fn decode_messages(payloads: Vec<String>) -> serde_json::Result<Vec<Value>> {
    payloads
        .into_iter()
        .map(|raw| serde_json::from_str(&raw))
        .collect()
}
