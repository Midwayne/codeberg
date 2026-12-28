//! The private worker and the read-only sidebar use the same SQL ordering.
use rusqlite::Connection;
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
