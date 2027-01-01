//! SQLite schema and low-level transactional read/write/delete queries.
use super::domain::{meta_of, record_from_meta, sha256_hex};
use super::error::SessionError;
use super::title::conversational_text;
use super::types::{SessionMeta, SessionRecord};
use crate::message_payloads;
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::Value;
use std::collections::HashMap;

pub(crate) const SCHEMA_SQL: &str = "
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
    END;";

pub(crate) fn check_revision(
    actual: Option<&str>,
    expected: Option<&str>,
) -> Result<(), SessionError> {
    if let Some(expected_rev) = expected {
        if actual != Some(expected_rev) {
            return Err(SessionError::Conflict(
                "chat changed during save, reload before retrying".to_owned(),
            ));
        }
    }

    Ok(())
}

pub(crate) fn read_head(
    tx: &Transaction<'_>,
    id: &str,
) -> Result<Option<(String, SessionMeta)>, SessionError> {
    let row = tx
        .query_row("SELECT revision,meta FROM chats WHERE id=?", [id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .optional()?;

    let Some((revision, raw_meta)) = row else {
        return Ok(None);
    };

    let meta: SessionMeta = serde_json::from_str(&raw_meta)?;
    if meta.id != id {
        return Err(SessionError::Corrupt(format!(
            "database chat id '{}' does not match requested id '{id}'",
            meta.id
        )));
    }

    Ok(Some((revision, meta)))
}

pub(crate) fn load_record_tx(
    tx: &Transaction<'_>,
    id: &str,
    offset: i64,
    limit: i64,
) -> Result<Option<(String, SessionRecord)>, SessionError> {
    let Some((revision, meta)) = read_head(tx, id)? else {
        return Ok(None);
    };

    let payloads = message_payloads(tx, id, offset, limit)?;
    let messages: Vec<Value> = payloads
        .into_iter()
        .map(|raw| serde_json::from_str(&raw))
        .collect::<Result<_, _>>()?;

    Ok(Some((revision, record_from_meta(meta, messages))))
}

pub(crate) fn write_record_tx(
    tx: &Transaction<'_>,
    record: &SessionRecord,
    expected_revision: Option<&str>,
) -> Result<(), SessionError> {
    let current = tx
        .query_row(
            "SELECT revision FROM chats WHERE id=?",
            [record.id.as_str()],
            |row| row.get::<_, String>(0),
        )
        .optional()?;

    check_revision(current.as_deref(), expected_revision)?;

    let existing_digests = load_digests(tx, &record.id)?;
    let meta_json = serde_json::to_string(&meta_of(record))?;
    let lowered_title = record.title.to_lowercase();

    tx.execute(
        "INSERT INTO chats VALUES(?,hex(randomblob(16)),?,?,?)
         ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,meta=excluded.meta,
         updated=excluded.updated,title=excluded.title",
        params![record.id, meta_json, record.updated_at, lowered_title],
    )?;

    let count = record.messages.len() as i64;
    tx.execute(
        "DELETE FROM messages WHERE chat=? AND pos>=?",
        params![record.id, count],
    )?;

    for (index, message) in record.messages.iter().enumerate() {
        let pos = index as i64;
        let payload = serde_json::to_string(message)?;
        let digest = sha256_hex(payload.as_bytes());

        if existing_digests.get(&pos).map(String::as_str) == Some(digest.as_str()) {
            continue;
        }

        let folded = conversational_text(message).to_lowercase();
        tx.execute(
            "DELETE FROM messages WHERE chat=? AND pos=?",
            params![record.id, pos],
        )?;
        tx.execute(
            "INSERT INTO messages VALUES(?,?,?,?,?)",
            params![record.id, pos, digest, payload, folded],
        )?;
    }

    let rows: i64 = tx.query_row(
        "SELECT count(*) FROM messages WHERE chat=?",
        [record.id.as_str()],
        |row| row.get(0),
    )?;

    if rows != count {
        return Err(SessionError::Corrupt(
            "incomplete SQLite message delta".to_owned(),
        ));
    }

    Ok(())
}

pub(crate) fn delete_chat_tx(
    tx: &Transaction<'_>,
    id: &str,
    expected_revision: Option<&str>,
) -> Result<u64, SessionError> {
    let current = tx
        .query_row("SELECT revision FROM chats WHERE id=?", [id], |row| {
            row.get::<_, String>(0)
        })
        .optional()?;

    check_revision(current.as_deref(), expected_revision)?;

    let bytes: i64 = tx.query_row(
        "SELECT COALESCE(sum(length(CAST(payload AS BLOB))),0) FROM messages WHERE chat=?",
        [id],
        |row| row.get(0),
    )?;

    tx.execute("DELETE FROM chats WHERE id=?", [id])?;

    Ok(bytes.max(0) as u64)
}

fn load_digests(tx: &Transaction<'_>, id: &str) -> Result<HashMap<i64, String>, SessionError> {
    let mut stmt = tx.prepare("SELECT pos,digest FROM messages WHERE chat=?")?;
    let rows = stmt.query_map([id], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;

    let mut map = HashMap::new();
    for entry in rows {
        let (pos, digest) = entry?;
        map.insert(pos, digest);
    }

    Ok(map)
}
