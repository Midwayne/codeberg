//! Atomic JSON session persistence with `.meta/` sidecars, `.blobs/` spilling, and `O_NOFOLLOW`.
use super::backend::SessionBackend;
use super::blobs::{prune_blobs, restore_messages, spill_messages};
use super::domain::{
    apply_patch_record, apply_retitle_record, build_upsert_plan, meta_of, summary_of,
    with_message_pin, UpsertPlan,
};
use super::error::{require_session_id, SessionError};
use super::fs_ops::{
    ensure_root_dir, entry_version, open_dir_nofollow, unlink_primary_checked, write_atomic_checked,
};
use super::json_meta::{
    has_saved_run_checked, load_stored_record, read_meta_checked, remember_saved_run_checked,
    store_sidecar,
};
use super::layout::{remove_side_files, session_run_bytes};
use super::types::{
    BackendKind, CachedMeta, SaveOptions, SessionMeta, SessionPatch, SessionRecord, SessionSummary,
    UpsertInput,
};
use crate::platform::Dir;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct JsonSessionBackend {
    dir: PathBuf,
    metas: Mutex<HashMap<String, CachedMeta>>,
}

impl JsonSessionBackend {
    pub fn open(dir: PathBuf) -> Result<Self, SessionError> {
        let _folder = ensure_root_dir(&dir)?;

        Ok(Self {
            dir,
            metas: Mutex::new(HashMap::new()),
        })
    }

    fn write_chat(
        &self,
        dir_fd: &Dir,
        record: &SessionRecord,
        responded: bool,
        expected_revision: Option<&str>,
    ) -> Result<(), SessionError> {
        let bytes = serde_json::to_vec(record)?;
        let name = format!("{}.json", record.id);
        let version = write_atomic_checked(dir_fd, &self.dir, &name, &bytes, expected_revision)?;

        let cached = CachedMeta {
            version,
            meta: meta_of(record),
            saved_run_id: responded.then(|| record.server_run_id.clone()).flatten(),
        };

        store_sidecar(dir_fd, &self.dir, &self.metas, &record.id, cached);

        Ok(())
    }

    fn write_with_blobs(
        &self,
        dir_fd: &Dir,
        record: &SessionRecord,
        responded: bool,
        expected_revision: Option<&str>,
    ) -> Result<(), SessionError> {
        let (spilled, refs) = spill_messages(dir_fd, &self.dir, &record.id, &record.messages)?;
        let stored = SessionRecord {
            messages: spilled,
            ..record.clone()
        };

        self.write_chat(dir_fd, &stored, responded, expected_revision)?;
        prune_blobs(&self.dir, &record.id, &refs);

        Ok(())
    }
}

impl SessionBackend for JsonSessionBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Json
    }

    fn dir(&self) -> &Path {
        &self.dir
    }

    fn revision(&self, id: &str) -> Result<Option<String>, SessionError> {
        require_session_id(id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;

        entry_version(&dir_fd, &format!("{id}.json"))
    }

    fn load(&self, id: &str) -> Result<Option<SessionRecord>, SessionError> {
        require_session_id(id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;
        let Some((mut record, _)) = load_stored_record(&dir_fd, id)? else {
            return Ok(None);
        };

        restore_messages(&dir_fd, id, &mut record.messages)?;
        Ok(Some(record))
    }

    fn page(
        &self,
        id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Option<SessionRecord>, SessionError> {
        require_session_id(id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;
        let Some((mut record, _)) = load_stored_record(&dir_fd, id)? else {
            return Ok(None);
        };

        let start = offset.min(record.messages.len());
        let end = start
            .saturating_add(limit.clamp(1, 400))
            .min(record.messages.len());

        record.messages = record.messages[start..end].to_vec();
        restore_messages(&dir_fd, id, &mut record.messages)?;

        Ok(Some(record))
    }

    fn meta(&self, id: &str) -> Result<Option<SessionMeta>, SessionError> {
        require_session_id(id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;

        read_meta_checked(&dir_fd, &self.dir, &self.metas, id)
    }

    fn list(&self) -> Result<Vec<SessionSummary>, SessionError> {
        let dir_fd = match open_dir_nofollow(&self.dir) {
            Ok(fd) => fd,
            Err(SessionError::Io(err)) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(Vec::new());
            }
            Err(err) => return Err(err),
        };

        let mut rows = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let name = entry?.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            let Some(id) = name_str.strip_suffix(".json") else {
                continue;
            };
            if require_session_id(id).is_err() {
                continue;
            }
            if let Ok(Some(meta)) = read_meta_checked(&dir_fd, &self.dir, &self.metas, id) {
                rows.push((name_str.to_owned(), meta));
            }
        }

        rows.sort_by(|(left, a), (right, b)| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| left.cmp(right))
        });

        Ok(rows
            .into_iter()
            .map(|(_, meta)| summary_of(&meta))
            .collect())
    }

    fn save(&self, record: &SessionRecord, options: &SaveOptions) -> Result<(), SessionError> {
        require_session_id(&record.id)?;
        let dir_fd = ensure_root_dir(&self.dir)?;

        self.write_with_blobs(
            &dir_fd,
            record,
            options.responded,
            options.expected_revision.as_deref(),
        )
    }

    fn upsert(&self, input: &UpsertInput, now_ms: i64) -> Result<SessionRecord, SessionError> {
        require_session_id(&input.id)?;
        let dir_fd = ensure_root_dir(&self.dir)?;
        let existing = self.load(&input.id)?;

        match build_upsert_plan(existing.as_ref(), input, now_ms) {
            UpsertPlan::KeepExisting(record) => {
                if let Some(expected) = input.expected_revision.as_deref() {
                    let current = entry_version(&dir_fd, &format!("{}.json", input.id))?;
                    if current.as_deref() != Some(expected) {
                        return Err(SessionError::Conflict(
                            "chat changed during save, reload before retrying".to_owned(),
                        ));
                    }
                }
                Ok(record)
            }
            UpsertPlan::Save { record, responded } => {
                self.write_with_blobs(
                    &dir_fd,
                    &record,
                    responded,
                    input.expected_revision.as_deref(),
                )?;
                Ok(record)
            }
        }
    }

    fn patch(
        &self,
        id: &str,
        patch: &SessionPatch,
        now_ms: i64,
    ) -> Result<Option<SessionRecord>, SessionError> {
        require_session_id(id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;
        let Some((stored, _)) = load_stored_record(&dir_fd, id)? else {
            return Ok(None);
        };

        let updated = apply_patch_record(&stored, patch, now_ms);
        self.write_chat(&dir_fd, &updated, false, patch.expected_revision.as_deref())?;

        Ok(Some(updated))
    }

    fn set_message_pin(
        &self,
        id: &str,
        message_id: &str,
        pinned: bool,
    ) -> Result<Option<Vec<String>>, SessionError> {
        require_session_id(id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;
        let Some((mut stored, _)) = load_stored_record(&dir_fd, id)? else {
            return Ok(None);
        };

        let pins = with_message_pin(stored.pinned_message_ids.as_deref(), message_id, pinned);
        stored.pinned_message_ids = pins.clone();
        self.write_chat(&dir_fd, &stored, false, None)?;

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
        let dir_fd = open_dir_nofollow(&self.dir)?;
        let Some(record) = self.load(id)? else {
            return Ok(None);
        };

        let Some(updated) = apply_retitle_record(&record, title, run_id, questions) else {
            return Ok(Some(record));
        };

        self.write_with_blobs(&dir_fd, &updated, false, None)?;
        Ok(Some(updated))
    }

    fn remove(&self, id: &str, expected_revision: Option<&str>) -> Result<(), SessionError> {
        require_session_id(id)?;
        let dir_fd = match open_dir_nofollow(&self.dir) {
            Ok(fd) => fd,
            Err(SessionError::Io(err)) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err),
        };

        unlink_primary_checked(&dir_fd, &format!("{id}.json"), expected_revision)?;

        self.metas
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
        remove_side_files(&self.dir, id);

        Ok(())
    }

    fn remove_older(&self, id: &str, cutoff_ms: i64) -> Result<Option<u64>, SessionError> {
        require_session_id(id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;
        let name = format!("{id}.json");

        let Some(version) = entry_version(&dir_fd, &name)? else {
            return Ok(None);
        };

        let Some(meta) = read_meta_checked(&dir_fd, &self.dir, &self.metas, id)? else {
            return Ok(None);
        };

        if meta.pinned == Some(true) || meta.updated_at >= cutoff_ms {
            return Ok(None);
        }

        let run_bytes = session_run_bytes(&self.dir, id);
        let Some(file_bytes) = unlink_primary_checked(&dir_fd, &name, Some(&version))? else {
            return Ok(None);
        };

        self.metas
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
        remove_side_files(&self.dir, id);

        Ok(Some(run_bytes + file_bytes))
    }

    fn has_saved_run(&self, meta: &SessionMeta) -> Result<bool, SessionError> {
        require_session_id(&meta.id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;

        has_saved_run_checked(&dir_fd, &self.metas, meta)
    }

    fn remember_saved_run(&self, meta: &SessionMeta) -> Result<(), SessionError> {
        require_session_id(&meta.id)?;
        let dir_fd = open_dir_nofollow(&self.dir)?;

        remember_saved_run_checked(&dir_fd, &self.dir, &self.metas, meta)
    }
}
