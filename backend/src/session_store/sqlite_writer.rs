//! Transactional SQLite session persistence matching `backend/src/agent/sessions.rs`.
use super::backend::SessionBackend;
use super::domain::{
    apply_patch_meta, apply_retitle_record, build_upsert_plan, record_from_meta, summary_of,
    with_message_pin, UpsertPlan,
};
use super::error::{require_session_id, SessionError};
use super::fs_ops::ensure_root_dir;
use super::layout::{remove_side_files, session_run_bytes};
use super::sqlite_tx::{
    check_revision, delete_chat_tx, load_record_tx, read_head, write_record_tx, SCHEMA_SQL,
};
use super::types::{
    BackendKind, SaveOptions, SessionMeta, SessionPatch, SessionRecord, SessionSummary, UpsertInput,
};
use crate::{message_payloads, session_metadata};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub struct SqliteSessionBackend {
    dir: PathBuf,
    conn: Mutex<Connection>,
}

impl SqliteSessionBackend {
    pub fn open(dir: PathBuf) -> Result<Self, SessionError> {
        let _folder = ensure_root_dir(&dir)?;
        let canonical_dir = fs::canonicalize(&dir)?;

        for name in [
            "sessions.sqlite",
            "sessions.sqlite-wal",
            "sessions.sqlite-shm",
            "sessions.sqlite-journal",
        ] {
            match fs::symlink_metadata(canonical_dir.join(name)) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(SessionError::Symlink(format!(
                        "refusing to open symlinked SQLite file '{name}'"
                    )));
                }
                Ok(_) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(SessionError::Io(err)),
            }
        }

        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;

        let conn = Connection::open_with_flags(canonical_dir.join("sessions.sqlite"), flags)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA_SQL)?;

        Ok(Self {
            dir,
            conn: Mutex::new(conn),
        })
    }

    fn lock_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl SessionBackend for SqliteSessionBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Sqlite
    }

    fn dir(&self) -> &Path {
        &self.dir
    }

    fn revision(&self, id: &str) -> Result<Option<String>, SessionError> {
        require_session_id(id)?;
        let conn = self.lock_conn();

        Ok(conn
            .query_row("SELECT revision FROM chats WHERE id=?", [id], |row| {
                row.get::<_, String>(0)
            })
            .optional()?)
    }

    fn load(&self, id: &str) -> Result<Option<SessionRecord>, SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let record = load_record_tx(&tx, id, 0, -1)?.map(|(_, rec)| rec);
        tx.commit()?;

        Ok(record)
    }

    fn page(
        &self,
        id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Option<SessionRecord>, SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let record =
            load_record_tx(&tx, id, offset as i64, limit.clamp(1, 400) as i64)?.map(|(_, rec)| rec);
        tx.commit()?;

        Ok(record)
    }

    fn meta(&self, id: &str) -> Result<Option<SessionMeta>, SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let meta = read_head(&tx, id)?.map(|(_, meta)| meta);
        tx.commit()?;

        Ok(meta)
    }

    fn list(&self) -> Result<Vec<SessionSummary>, SessionError> {
        let conn = self.lock_conn();
        let values = session_metadata(&conn, "")
            .map_err(|err| SessionError::Corrupt(format!("failed to list SQLite chats: {err}")))?;

        values
            .into_iter()
            .map(|value| serde_json::from_value::<SessionMeta>(value).map(|meta| summary_of(&meta)))
            .collect::<Result<Vec<_>, _>>()
            .map_err(SessionError::from)
    }

    fn save(&self, record: &SessionRecord, options: &SaveOptions) -> Result<(), SessionError> {
        require_session_id(&record.id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        write_record_tx(&tx, record, options.expected_revision.as_deref())?;
        tx.commit()?;

        Ok(())
    }

    fn upsert(&self, input: &UpsertInput, now_ms: i64) -> Result<SessionRecord, SessionError> {
        require_session_id(&input.id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let existing_pair = load_record_tx(&tx, &input.id, 0, -1)?;
        let current_rev = existing_pair.as_ref().map(|(rev, _)| rev.as_str());
        check_revision(current_rev, input.expected_revision.as_deref())?;

        let existing = existing_pair.as_ref().map(|(_, rec)| rec);
        let result = match build_upsert_plan(existing, input, now_ms) {
            UpsertPlan::KeepExisting(record) => record,
            UpsertPlan::Save { record, .. } => {
                write_record_tx(&tx, &record, current_rev)?;
                record
            }
        };

        tx.commit()?;
        Ok(result)
    }

    fn patch(
        &self,
        id: &str,
        patch: &SessionPatch,
        now_ms: i64,
    ) -> Result<Option<SessionRecord>, SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let Some((revision, meta)) = read_head(&tx, id)? else {
            return Ok(None);
        };

        check_revision(Some(revision.as_str()), patch.expected_revision.as_deref())?;

        let updated_meta = apply_patch_meta(&meta, patch, now_ms);
        tx.execute(
            "UPDATE chats SET revision=hex(randomblob(16)),meta=?,title=? WHERE id=?",
            params![
                serde_json::to_string(&updated_meta)?,
                updated_meta.title.to_lowercase(),
                id
            ],
        )?;

        let payloads = message_payloads(&tx, id, 0, -1)?;
        tx.commit()?;

        let messages: Vec<Value> = payloads
            .into_iter()
            .map(|raw| serde_json::from_str(&raw))
            .collect::<Result<_, _>>()?;

        Ok(Some(record_from_meta(updated_meta, messages)))
    }

    fn set_message_pin(
        &self,
        id: &str,
        message_id: &str,
        pinned: bool,
    ) -> Result<Option<Vec<String>>, SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let Some((_, mut meta)) = read_head(&tx, id)? else {
            return Ok(None);
        };

        let pins = with_message_pin(meta.pinned_message_ids.as_deref(), message_id, pinned);
        meta.pinned_message_ids = pins.clone();

        tx.execute(
            "UPDATE chats SET revision=hex(randomblob(16)),meta=? WHERE id=?",
            params![serde_json::to_string(&meta)?, id],
        )?;
        tx.commit()?;

        Ok(Some(pins.unwrap_or_default()))
    }

    fn retitle(
        &self,
        id: &str,
        title: &str,
        run_id: &str,
        questions: &str,
    ) -> Result<Option<SessionRecord>, SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let Some((revision, record)) = load_record_tx(&tx, id, 0, -1)? else {
            return Ok(None);
        };

        let Some(updated) = apply_retitle_record(&record, title, run_id, questions) else {
            tx.commit()?;
            return Ok(Some(record));
        };

        write_record_tx(&tx, &updated, Some(&revision))?;
        tx.commit()?;

        Ok(Some(updated))
    }

    fn remove(&self, id: &str, expected_revision: Option<&str>) -> Result<(), SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        delete_chat_tx(&tx, id, expected_revision)?;
        tx.commit()?;

        remove_side_files(&self.dir, id);
        Ok(())
    }

    fn remove_older(&self, id: &str, cutoff_ms: i64) -> Result<Option<u64>, SessionError> {
        require_session_id(id)?;
        let mut conn = self.lock_conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let Some((revision, meta)) = read_head(&tx, id)? else {
            return Ok(None);
        };

        if meta.pinned == Some(true) || meta.updated_at >= cutoff_ms {
            return Ok(None);
        }

        let run_bytes = session_run_bytes(&self.dir, id);
        let db_bytes = delete_chat_tx(&tx, id, Some(&revision))?;
        tx.commit()?;

        remove_side_files(&self.dir, id);
        Ok(Some(run_bytes + db_bytes))
    }

    fn has_saved_run(&self, _meta: &SessionMeta) -> Result<bool, SessionError> {
        Ok(false)
    }

    fn remember_saved_run(&self, _meta: &SessionMeta) -> Result<(), SessionError> {
        Ok(())
    }
}
