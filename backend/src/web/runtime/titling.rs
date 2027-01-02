//! Automatic chat title generation on first/third user turns with clean shutdown drain.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::tasks::title::{
    is_short_question, run_title_task, short_question_title, title_transcript, TitleMessage,
    TitleTask,
};
use codeberg_agent::tasks::{TaskEmitter, TaskUsage};
use codeberg_d::run_manager::{RunRecord, RunStatus};
use codeberg_d::session_store::SessionStore;
use codeberg_llm::GenaiProvider;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::bridges::native_exec::provider::{
    resolve_choice_model, resolve_model, resolve_role_model, ModelRole,
};
use super::bridges::native_exec::usage::{build_usage_metric, record_usage};
use super::config::StandaloneEnv;

const TITLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Runtime handles needed to resolve summary/chat models and record title token usage.
#[derive(Clone)]
pub(crate) struct TitleRunnerConfig {
    pub home: PathBuf,
    pub env: StandaloneEnv,
    pub shared_genai: Arc<GenaiProvider>,
    pub failed_usage_writes: Arc<AtomicU64>,
    pub project_id: String,
}

struct PendingTitle {
    questions: String,
    rx: watch::Receiver<Option<Option<String>>>,
    cancel: CancellationToken,
}

/// Owns background chat-title generation and save tasks for one project runtime.
pub(crate) struct RunTitles {
    config: TitleRunnerConfig,
    root_cancel: CancellationToken,
    pending: Mutex<HashMap<String, PendingTitle>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl RunTitles {
    pub(crate) fn new(config: TitleRunnerConfig) -> Self {
        Self {
            config,
            root_cancel: CancellationToken::new(),
            pending: Mutex::new(HashMap::new()),
            tasks: Mutex::new(Vec::new()),
        }
    }

    /// Starts naming a chat on the first non-control assistant chunk (first or third question).
    pub(crate) fn start(&self, store: SessionStore, record: &RunRecord, messages: &[Value]) {
        if self.root_cancel.is_cancelled() || !is_title_turn(messages) {
            return;
        }

        let title_messages = extract_user_title_messages(messages);
        let transcript = title_transcript(&title_messages);

        if transcript.is_empty() {
            return;
        }

        let questions = format!("{:x}", Sha256::digest(transcript.as_bytes()));
        let cancel = self.root_cancel.child_token();
        let (tx, rx) = watch::channel(None);

        {
            let mut guard = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());

            if guard.contains_key(&record.id) {
                return;
            }

            guard.insert(
                record.id.clone(),
                PendingTitle {
                    questions: questions.clone(),
                    rx,
                    cancel: cancel.clone(),
                },
            );
        }

        let chat_id = record.chat_id.clone();
        let run_id = record.id.clone();
        let selection = record.selection.clone();
        let cfg = self.config.clone();

        let handle = tokio::spawn(async move {
            let outcome = generate_title(
                &store,
                &cfg,
                &chat_id,
                &run_id,
                &questions,
                title_messages,
                selection.as_ref(),
                cancel,
            )
            .await;

            let _ = tx.send(Some(outcome));
        });

        self.track(handle);
    }

    /// Persists the pending title after run settlement, or cancels it on failure/interruption.
    pub(crate) async fn apply(
        &self,
        store: SessionStore,
        chat_id: &str,
        run_id: &str,
        status: RunStatus,
    ) {
        let pending = {
            let mut guard = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(run_id)
        };

        let Some(mut pending) = pending else {
            return;
        };

        if !matches!(status, RunStatus::Completed | RunStatus::Stopped) {
            pending.cancel.cancel();
            return;
        }

        let ready = pending.rx.borrow().clone();

        if let Some(ready_title) = ready {
            if let Some(title) = ready_title {
                let _ = store
                    .retitle(chat_id, &title, run_id, &pending.questions)
                    .await;
            }
            return;
        }

        let chat_id = chat_id.to_owned();
        let run_id = run_id.to_owned();
        let handle = tokio::spawn(async move {
            if pending.rx.wait_for(Option::is_some).await.is_ok() {
                let resolved = pending.rx.borrow().clone().flatten();

                if let Some(title) = resolved {
                    let _ = store
                        .retitle(&chat_id, &title, &run_id, &pending.questions)
                        .await;
                }
            }
        });

        self.track(handle);
    }

    /// Cancels all in-flight title requests and awaits every spawned title task.
    pub(crate) async fn close(&self) {
        self.root_cancel.cancel();

        {
            let mut guard = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (_, entry) in guard.drain() {
                entry.cancel.cancel();
            }
        }

        loop {
            let batch: Vec<JoinHandle<()>> = {
                let mut guard = self
                    .tasks
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                std::mem::take(&mut *guard)
            };

            if batch.is_empty() {
                break;
            }

            for handle in batch {
                let _ = handle.await;
            }
        }
    }

    fn track(&self, handle: JoinHandle<()>) {
        let mut guard = self
            .tasks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.retain(|existing| !existing.is_finished());
        guard.push(handle);
    }
}

#[allow(clippy::too_many_arguments)]
async fn generate_title(
    store: &SessionStore,
    cfg: &TitleRunnerConfig,
    chat_id: &str,
    run_id: &str,
    questions: &str,
    title_messages: Vec<TitleMessage>,
    selection: Option<&Value>,
    cancel: CancellationToken,
) -> Option<String> {
    if cancel.is_cancelled() || !wants_title(store, chat_id, questions).await {
        return None;
    }

    if title_messages.len() == 1 && is_short_question(&title_messages) {
        let title = short_question_title(&title_messages);
        return (!title.is_empty()).then_some(title);
    }

    let resolved = selection
        .and_then(|sel| sel.get("summary"))
        .and_then(|choice| resolve_choice_model(&cfg.home, &cfg.env, &cfg.shared_genai, choice))
        .or_else(|| resolve_role_model(&cfg.home, &cfg.env, &cfg.shared_genai, ModelRole::Summary))
        .or_else(|| resolve_model(&cfg.home, &cfg.env, &cfg.shared_genai, selection).ok())?;

    let task = TitleTask {
        target: resolved.target,
        model_spec: resolved.model_spec,
        pricing: resolved.pricing,
        messages: title_messages,
    };

    let emitter = TitleUsageEmitter {
        usage_dir: cfg.home.join("usage"),
        project_id: cfg.project_id.clone(),
        chat_id: chat_id.to_owned(),
        run_id: run_id.to_owned(),
        model_key: resolved.model_key,
        failed_usage_writes: Arc::clone(&cfg.failed_usage_writes),
    };

    let result = tokio::time::timeout(
        TITLE_TIMEOUT,
        run_title_task(&task, resolved.provider.as_ref(), &emitter, cancel),
    )
    .await;

    result.ok().and_then(Result::ok).flatten()
}

async fn wants_title(store: &SessionStore, chat_id: &str, questions: &str) -> bool {
    let Ok(meta) = store.meta(chat_id).await else {
        return false;
    };

    match meta {
        None => true,
        Some(meta) => {
            !meta.title_edited.unwrap_or(false)
                && meta.parent_id.is_none()
                && meta.titled_questions.as_deref() != Some(questions)
        }
    }
}

fn is_title_turn(messages: &[Value]) -> bool {
    let newest_user = messages
        .iter()
        .rev()
        .find(|msg| msg.get("role").and_then(Value::as_str) == Some("user"));

    let Some(newest) = newest_user else {
        return false;
    };

    if is_scheduled_follow_up(newest) {
        return false;
    }

    let questions = extract_user_title_messages(messages);

    matches!(questions.len(), 1 | 3)
        && questions
            .first()
            .is_some_and(|first| !first.text.trim().is_empty())
}

fn extract_user_title_messages(messages: &[Value]) -> Vec<TitleMessage> {
    messages
        .iter()
        .filter(|msg| {
            msg.get("role").and_then(Value::as_str) == Some("user") && !is_scheduled_follow_up(msg)
        })
        .map(|msg| TitleMessage {
            role: "user".to_owned(),
            text: message_text(msg),
            scheduled_follow_up: false,
        })
        .collect()
}

fn is_scheduled_follow_up(message: &Value) -> bool {
    message
        .pointer("/metadata/codeberg/scheduled")
        .and_then(Value::as_bool)
        == Some(true)
        || message
            .pointer("/metadata/scheduled")
            .and_then(Value::as_bool)
            == Some(true)
}

fn message_text(message: &Value) -> String {
    message
        .get("parts")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

struct TitleUsageEmitter {
    usage_dir: PathBuf,
    project_id: String,
    chat_id: String,
    run_id: String,
    model_key: String,
    failed_usage_writes: Arc<AtomicU64>,
}

#[async_trait]
impl TaskEmitter for TitleUsageEmitter {
    async fn emit(&self, _chunk: codeberg_agent::stream_v1::UiStreamChunk) {}

    async fn on_usage(&self, usage: TaskUsage) {
        let metric = build_usage_metric(
            "chat",
            Some(&self.project_id),
            Some(&self.chat_id),
            Some(&self.run_id),
            &self.model_key,
            &usage.model_spec,
            &usage.usage,
            usage.cost_usd,
        );
        record_usage(&self.usage_dir, metric, &self.failed_usage_writes);
    }
}
