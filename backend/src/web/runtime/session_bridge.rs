//! `RunSessionHook` adapter over `SessionStore` with compact-history restoration.
use super::titling::{RunTitles, TitleRunnerConfig};
use codeberg_d::run_manager::{
    BoxFuture, RunError, RunInput, RunJournalWriter, RunRecord, RunSessionHook, SettledRunSnapshot,
};
use codeberg_d::session_store::{
    save_run_session, RunSnapshot as SessionRunSnapshot, SessionError, SessionStore, UpsertInput,
    WriteGate,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

const RELOAD_HISTORY_MSG: &str =
    "Chat history changed in another tab. Reload this chat before sending a follow-up.";

/// Bridges `run_manager::RunSessionHook` to `session_store::SessionStore` and auto-titling.
pub(crate) struct StoreSessionHook {
    store: SessionStore,
    gate: WriteGate,
    titles: Arc<RunTitles>,
}

impl StoreSessionHook {
    pub(crate) fn new(store: SessionStore, gate: WriteGate, title_cfg: TitleRunnerConfig) -> Self {
        Self {
            store,
            gate,
            titles: Arc::new(RunTitles::new(title_cfg)),
        }
    }
}

impl RunSessionHook for StoreSessionHook {
    fn validate_and_restore<'a>(
        &'a self,
        input: &'a mut RunInput,
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async move {
            restore_compact_history(&self.store, input).await?;
            validate_server_history(&self.store, input).await
        })
    }

    fn on_admission_publish<'a>(
        &'a self,
        record: &'a RunRecord,
        messages: &'a [Value],
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async move {
            let _guard = self.gate.try_acquire_write().map_err(session_to_run_err)?;

            self.store
                .upsert(UpsertInput {
                    id: record.chat_id.clone(),
                    messages: messages.to_vec(),
                    server_run_id: Some(record.id.clone()),
                    ..Default::default()
                })
                .await
                .map_err(session_to_run_err)?;

            Ok(())
        })
    }

    fn on_first_output(&self, record: &RunRecord, messages: &[Value]) {
        self.titles.start(self.store.clone(), record, messages);
    }

    fn on_run_settled<'a>(
        &'a self,
        snapshot: &'a SettledRunSnapshot,
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async move {
            let history = match &snapshot.record.messages {
                Some(messages) => messages.clone(),
                None => {
                    let dir = self
                        .store
                        .dir()
                        .join(".runs")
                        .join(&snapshot.record.chat_id)
                        .join(&snapshot.record.id);
                    RunJournalWriter::new(dir)
                        .history(&snapshot.record)
                        .await
                        .map_err(|err| RunError::internal("journal_history", err.to_string()))?
                }
            };

            let meta = self
                .store
                .meta(&snapshot.record.chat_id)
                .await
                .map_err(session_to_run_err)?;

            save_run_session(
                &self.store,
                &SessionRunSnapshot {
                    chat_id: &snapshot.record.chat_id,
                    run_id: &snapshot.record.id,
                    history: &history,
                    events: &snapshot.events,
                    recovering: meta.as_ref(),
                },
            )
            .await
            .map_err(session_to_run_err)?;

            self.titles
                .apply(
                    self.store.clone(),
                    &snapshot.record.chat_id,
                    &snapshot.record.id,
                    snapshot.record.status,
                )
                .await;

            Ok(())
        })
    }

    fn on_close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.titles.close().await;
        })
    }

    fn server_run_id<'a>(
        &'a self,
        chat_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, RunError>> {
        Box::pin(async move {
            let meta = self.store.meta(chat_id).await.map_err(session_to_run_err)?;
            Ok(meta.and_then(|item| item.server_run_id))
        })
    }
}

async fn restore_compact_history(
    store: &SessionStore,
    input: &mut RunInput,
) -> Result<(), RunError> {
    let Some(history) = input.history.take() else {
        return Ok(());
    };

    let record = store
        .load(&input.chat_id)
        .await
        .map_err(session_to_run_err)?;
    let Some(record) = record.filter(|item| item.server_run_id.is_some()) else {
        return Err(RunError::conflict("history_changed", RELOAD_HISTORY_MSG));
    };

    let sent: HashMap<String, Value> = input
        .messages
        .iter()
        .filter_map(|msg| {
            msg.get("id")
                .and_then(Value::as_str)
                .map(|id| (id.to_owned(), msg.clone()))
        })
        .collect();

    let mut rebuilt = Vec::with_capacity(history.len());
    for (index, id) in history.iter().enumerate() {
        let saved = record
            .messages
            .get(index)
            .filter(|msg| msg.get("id").and_then(Value::as_str) == Some(id.as_str()));

        if let Some(msg) = saved.or_else(|| sent.get(id)) {
            rebuilt.push(msg.clone());
        } else {
            return Err(RunError::conflict("history_changed", RELOAD_HISTORY_MSG));
        }
    }

    input.messages = rebuilt;
    Ok(())
}

async fn validate_server_history(
    store: &SessionStore,
    input: &mut RunInput,
) -> Result<(), RunError> {
    let meta = store
        .meta(&input.chat_id)
        .await
        .map_err(session_to_run_err)?;
    if meta.and_then(|item| item.server_run_id).is_none() {
        return Ok(());
    }

    let record = store
        .load(&input.chat_id)
        .await
        .map_err(session_to_run_err)?;
    let Some(record) = record.filter(|item| item.server_run_id.is_some()) else {
        return Ok(());
    };

    let regenerate = input.trigger.as_deref() == Some("regenerate-message");
    let drop_last = regenerate
        && record
            .messages
            .last()
            .and_then(|msg| msg.get("role"))
            .and_then(Value::as_str)
            == Some("assistant");

    let prefix = if drop_last {
        &record.messages[..record.messages.len().saturating_sub(1)]
    } else {
        &record.messages[..]
    };

    let valid_len = if regenerate {
        input.messages.len() == prefix.len()
    } else {
        input.messages.len() > prefix.len()
    };

    if !valid_len
        || !prefix
            .iter()
            .enumerate()
            .all(|(idx, saved)| matches_history(saved, input.messages.get(idx)))
    {
        return Err(RunError::conflict("history_changed", RELOAD_HISTORY_MSG));
    }

    let mut merged = prefix.to_vec();
    merged.extend_from_slice(&input.messages[prefix.len()..]);
    input.messages = merged;

    Ok(())
}

fn matches_history(saved: &Value, submitted: Option<&Value>) -> bool {
    let Some(submitted) = submitted else {
        return false;
    };

    if saved.get("id") != submitted.get("id") || saved.get("role") != submitted.get("role") {
        return false;
    }

    saved.get("role").and_then(Value::as_str) == Some("assistant") || saved == submitted
}

fn session_to_run_err(err: SessionError) -> RunError {
    match err {
        SessionError::Busy(msg) | SessionError::Conflict(msg) => {
            RunError::conflict("session_busy", msg)
        }
        SessionError::InvalidId(msg)
        | SessionError::InvalidMessageId(msg)
        | SessionError::InvalidTitle(msg) => RunError::bad_request("invalid_session", msg),
        SessionError::MixedStore(msg) | SessionError::Symlink(msg) | SessionError::Corrupt(msg) => {
            RunError::internal("session_storage", msg)
        }
        SessionError::Io(err) => RunError::internal("session_storage", err.to_string()),
        SessionError::Sqlite(err) => RunError::internal("session_storage", err.to_string()),
        SessionError::Json(err) => RunError::internal("session_storage", err.to_string()),
    }
}
