//! Keep UI payloads opaque. Only conversational text enters the trigram index.
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::time::Duration;

fn open() -> Result<Connection> {
    let db = Connection::open("sessions.sqlite")?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("
        PRAGMA journal_mode=WAL;
        PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS chats(
          id TEXT PRIMARY KEY, revision TEXT NOT NULL, meta TEXT NOT NULL,
          updated INTEGER NOT NULL, title TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS recent ON chats(updated DESC,id);
        CREATE TABLE IF NOT EXISTS messages(
          chat TEXT REFERENCES chats(id) ON DELETE CASCADE, pos INTEGER,
          digest TEXT NOT NULL, payload TEXT NOT NULL, folded TEXT NOT NULL,
          UNIQUE(chat,pos));
        CREATE VIRTUAL TABLE IF NOT EXISTS terms USING fts5(folded,tokenize='trigram case_sensitive 1');
        CREATE TRIGGER IF NOT EXISTS inserted AFTER INSERT ON messages BEGIN
          INSERT INTO terms(rowid,folded) VALUES(new.rowid,new.folded);
        END;
        CREATE TRIGGER IF NOT EXISTS removed AFTER DELETE ON messages BEGIN
          DELETE FROM terms WHERE rowid=old.rowid;
        END;")?;
    Ok(db)
}

pub(super) fn handle(slot: &mut Option<Connection>, req: &Value) -> Result<Value> {
    if slot.is_none() {
        *slot = Some(open()?);
    }
    let db = slot.as_mut().unwrap();
    let id = req["id"].as_str().unwrap_or_default();
    let op = req["op"].as_str().ok_or("missing operation")?;
    if op == "list" {
        return list(db, req["query"].as_str().unwrap_or_default());
    }

    let writing = matches!(op, "save" | "delete");
    let tx = db.transaction_with_behavior(if writing {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    })?;
    let head = tx
        .query_row("SELECT revision,meta FROM chats WHERE id=?", [id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .optional()?;
    let revision = head.as_ref().map(|r| r.0.as_str());

    if writing && revision != req["revision"].as_str() {
        return Err("chat changed during save, reload before retrying".into());
    }
    let out = match op {
        "save" => save(&tx, id, req)?,
        "delete" => {
            let bytes: i64 = tx.query_row(
                "SELECT COALESCE(sum(length(CAST(payload AS BLOB))),0) FROM messages WHERE chat=?",
                [id],
                |r| r.get(0),
            )?;
            tx.execute("DELETE FROM chats WHERE id=?", [id])?;
            json!(bytes)
        }
        "head" | "load" | "page" => {
            let Some((revision, meta)) = head else {
                return Ok(Value::Null);
            };
            let meta: Value = serde_json::from_str(&meta)?;
            let mut out = json!({"meta":meta,"revision":revision});
            if op == "head" {
                if req["metadataOnly"] != true {
                    out["hashes"] = json!(tx
                        .prepare("SELECT digest FROM messages WHERE chat=? ORDER BY pos")?
                        .query_map([id], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?);
                }
            } else {
                let offset = req["offset"].as_i64().unwrap_or(0).max(0);
                let limit = if op == "page" {
                    req["limit"].as_i64().unwrap_or(100).clamp(1, 400)
                } else {
                    -1
                };
                out["messages"] = json!(tx
                    .prepare(
                        "SELECT payload FROM messages WHERE chat=? AND pos>=? ORDER BY pos LIMIT ?"
                    )?
                    .query_map(params![id, offset, limit], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?);
            }
            out
        }
        _ => return Err("unknown operation".into()),
    };
    tx.commit()?;
    Ok(out)
}

fn save(db: &Connection, id: &str, req: &Value) -> Result<Value> {
    let meta = &req["meta"];
    let count = req["count"].as_i64().ok_or("missing count")?;
    db.execute(
        "INSERT INTO chats VALUES(?,hex(randomblob(16)),?,?,?)
        ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,meta=excluded.meta,
        updated=excluded.updated,title=excluded.title",
        params![
            id,
            meta.to_string(),
            meta["updatedAt"].as_i64(),
            req["title"].as_str()
        ],
    )?;
    db.execute(
        "DELETE FROM messages WHERE chat=? AND pos>=?",
        params![id, count],
    )?;

    for item in req["changes"].as_array().ok_or("missing changes")? {
        let pos = item["pos"].as_i64().ok_or("missing position")?;
        if !(0..count).contains(&pos) {
            return Err("invalid message position".into());
        }
        db.execute(
            "DELETE FROM messages WHERE chat=? AND pos=?",
            params![id, pos],
        )?;
        db.execute(
            "INSERT INTO messages VALUES(?,?,?,?,?)",
            params![
                id,
                pos,
                item["digest"].as_str(),
                item["payload"].as_str(),
                item["folded"].as_str()
            ],
        )?;
    }
    let rows: i64 = db.query_row("SELECT count(*) FROM messages WHERE chat=?", [id], |r| {
        r.get(0)
    })?;
    if count != rows {
        return Err("incomplete message delta".into());
    }
    Ok(Value::Null)
}

fn list(db: &Connection, query: &str) -> Result<Value> {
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
    Ok(Value::Array(out))
}
