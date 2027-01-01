//! Async durable run journal with group-commit appends, 32 MiB cap, and guaranteed handle release.
use super::content::{read_verified_content, store_shared_messages};
use super::journal_io::{
    create_run_dir, flush_loop, join_io_error, messages_dir, read_stored_journal, JournalInner,
    PendingWrite, QueueState, WriterState,
};
use super::payloads::write_atomic_synced;
use super::types::{JournalEntry, MessageRefs, RunRecord};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{oneshot, watch, Mutex as AsyncMutex};

pub const MAX_JOURNAL_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub struct StoredJournal {
    pub record: RunRecord,
    pub entries: Vec<JournalEntry>,
}

#[derive(Clone)]
pub struct RunJournalWriter {
    inner: Arc<JournalInner>,
}

impl RunJournalWriter {
    pub fn new(directory: PathBuf) -> Self {
        Self::with_max_bytes(directory, MAX_JOURNAL_BYTES)
    }

    pub fn with_max_bytes(directory: PathBuf, max_bytes: usize) -> Self {
        let (flushing_tx, _) = watch::channel(false);
        let queue = QueueState {
            pending: Vec::new(),
            flushing: false,
            closed: false,
            flushing_tx,
        };
        let writer = WriterState {
            file: None,
            bytes: 0,
            stored_outputs: HashSet::new(),
            created_messages: Vec::new(),
        };

        Self {
            inner: Arc::new(JournalInner {
                directory,
                max_bytes,
                queue: Mutex::new(queue),
                commit_gate: AsyncMutex::new(()),
                writer: Arc::new(Mutex::new(writer)),
            }),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.inner.directory
    }

    pub fn has_open_handle(&self) -> bool {
        self.inner
            .writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .file
            .is_some()
    }

    pub async fn create(&self, record: &mut RunRecord) -> io::Result<()> {
        let dir = self.inner.directory.clone();
        tokio::task::spawn_blocking(move || create_run_dir(&dir))
            .await
            .map_err(join_io_error)??;

        self.save(record).await
    }

    pub async fn save(&self, record: &mut RunRecord) -> io::Result<()> {
        let dir = self.inner.directory.clone();
        let writer = Arc::clone(&self.inner.writer);
        let mut to_store = record.clone();

        let saved_refs = tokio::task::spawn_blocking(move || -> io::Result<MessageRefs> {
            if to_store.message_refs.is_absent() {
                let refs = match &to_store.messages {
                    Some(messages) => {
                        let mut guard = writer.lock().unwrap_or_else(|e| e.into_inner());
                        store_shared_messages(
                            &messages_dir(&dir),
                            messages,
                            &mut guard.created_messages,
                        )?
                    }
                    None => Vec::new(),
                };
                to_store.message_refs = MessageRefs::Valid(refs);
            }

            let refs = to_store.message_refs.clone();
            to_store.messages = None;

            let bytes = serde_json::to_vec(&to_store)?;
            write_atomic_synced(&dir.join("run.json"), &bytes)?;

            Ok(refs)
        })
        .await
        .map_err(join_io_error)??;

        record.message_refs = saved_refs;

        Ok(())
    }

    pub async fn history(&self, record: &RunRecord) -> io::Result<Vec<Value>> {
        if let Some(messages) = &record.messages {
            return Ok(messages.clone());
        }

        let refs = match &record.message_refs {
            MessageRefs::Invalid => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid journal message list",
                ))
            }
            MessageRefs::Absent => return Ok(Vec::new()),
            MessageRefs::Valid(refs) => refs.clone(),
        };

        let dir = messages_dir(&self.inner.directory);

        tokio::task::spawn_blocking(move || {
            let mut messages = Vec::with_capacity(refs.len());

            for digest in &refs {
                let json = read_verified_content(&dir, digest, true)?;
                let message: Value = serde_json::from_str(&json)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                messages.push(message);
            }

            Ok(messages)
        })
        .await
        .map_err(join_io_error)?
    }

    pub fn enqueue(&self, entry: &JournalEntry) -> io::Result<oneshot::Receiver<io::Result<()>>> {
        let line = entry.to_json_line()?;
        let logical_bytes = line.len();
        let (tx, rx) = oneshot::channel();

        let should_spawn = {
            let mut queue = self.inner.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.pending.push(PendingWrite {
                line,
                logical_bytes,
                tx,
            });

            if queue.flushing {
                false
            } else {
                queue.flushing = true;
                queue.flushing_tx.send_replace(true);
                true
            }
        };

        if should_spawn {
            let inner = Arc::clone(&self.inner);
            tokio::spawn(async move {
                tokio::task::yield_now().await;
                flush_loop(inner).await;
            });
        }

        Ok(rx)
    }

    pub async fn append(&self, entry: &JournalEntry) -> io::Result<()> {
        let rx = self.enqueue(entry)?;

        rx.await.map_err(|_| {
            io::Error::new(io::ErrorKind::BrokenPipe, "journal flush task cancelled")
        })?
    }

    pub async fn close(&self) -> io::Result<()> {
        let mut rx = {
            let mut queue = self.inner.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.closed = true;
            queue.flushing_tx.subscribe()
        };

        let _ = rx.wait_for(|flushing| !*flushing).await;

        let _gate = self.inner.commit_gate.lock().await;
        let writer = Arc::clone(&self.inner.writer);

        tokio::task::spawn_blocking(move || {
            let mut guard = writer.lock().unwrap_or_else(|e| e.into_inner());
            guard.file = None;
        })
        .await
        .map_err(join_io_error)?;

        Ok(())
    }

    pub async fn discard(&self) -> io::Result<()> {
        let _ = self.close().await;

        let dir = self.inner.directory.clone();
        let created = {
            let mut guard = self.inner.writer.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut guard.created_messages)
        };

        tokio::task::spawn_blocking(move || {
            let _ = fs::remove_dir_all(&dir);

            for path in created {
                let _ = fs::remove_file(path);
            }

            let _ = fs::remove_dir(messages_dir(&dir));
        })
        .await
        .map_err(join_io_error)?;

        Ok(())
    }

    pub async fn read(&self) -> io::Result<Option<StoredJournal>> {
        let dir = self.inner.directory.clone();
        let max_bytes = self.inner.max_bytes;
        let writer = Arc::clone(&self.inner.writer);

        let Some((mut record, entries, decoded_bytes)) =
            tokio::task::spawn_blocking(move || read_stored_journal(&dir, max_bytes))
                .await
                .map_err(join_io_error)??
        else {
            return Ok(None);
        };

        {
            let mut guard = writer.lock().unwrap_or_else(|e| e.into_inner());
            guard.bytes = decoded_bytes;
        }

        if record.messages.is_some() {
            let mut compacted = record.clone();
            compacted.message_refs = MessageRefs::Absent;

            if self.save(&mut compacted).await.is_ok() {
                compacted.messages = None;
                record = compacted;
            }
        }

        Ok(Some(StoredJournal { record, entries }))
    }
}
