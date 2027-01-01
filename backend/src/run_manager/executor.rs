//! Extensible RunExecutor trait, execution lifecycle, and terminal settlement.
use super::abort::{AbortReason, AbortSignal};
use super::consume::{check_aborted, consume_stream};
use super::terminal::{closing_chunks, terminal_chunk};
use super::types::{now_ms, BoxFuture, RunError, RunSessionHook, RunStatus};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;

pub use super::handle::RunHandle;
pub use super::stream::RunStream;

#[derive(Clone)]
pub struct ExecutionRequest {
    pub chat_id: String,
    pub run_id: String,
    pub request_id: String,
    pub messages: Vec<Value>,
    pub selection: Option<Value>,
    pub trigger: Option<String>,
    pub signal: AbortSignal,
}

#[derive(Debug, Clone)]
pub enum ExecutionEvent {
    Chunk(Value),
    Tool(Value),
    StreamError(String),
}

pub struct ExecutionStream {
    pub events: mpsc::Receiver<ExecutionEvent>,
    pub on_close: Option<Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>>,
}

impl ExecutionStream {
    pub fn new(events: mpsc::Receiver<ExecutionEvent>) -> Self {
        Self {
            events,
            on_close: None,
        }
    }
}

/// Dependency-inverted execution backend (mock in tests, native executor in production).
pub trait RunExecutor: Send + Sync {
    fn start(&self, request: ExecutionRequest) -> BoxFuture<'_, Result<ExecutionStream, RunError>>;
}

pub async fn execute_run(
    run: Arc<RunHandle>,
    executor: Arc<dyn RunExecutor>,
    session_hook: Arc<dyn RunSessionHook>,
    on_finish: impl FnOnce(),
) {
    let mut close_hook: Option<Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>> = None;
    let outcome = run_execution_body(&run, executor.as_ref(), &session_hook, &mut close_hook).await;

    if let Err(error) = outcome {
        if run.abort_reason().is_none() {
            run.abort(AbortReason::Error(error.clone()));
        }

        let final_status = match run.abort_reason() {
            Some(AbortReason::Shutdown) => RunStatus::Interrupted,
            Some(AbortReason::Stop) => RunStatus::Stopped,
            Some(AbortReason::Error(_)) | None => RunStatus::Failed,
        };

        run.update_record(|record| {
            record.status = final_status;
            record.error = Some(error);
        });
    }

    finalize_run(&run, session_hook.as_ref(), close_hook).await;
    on_finish();
    run.mark_settled();
}

async fn run_execution_body(
    run: &Arc<RunHandle>,
    executor: &dyn RunExecutor,
    session_hook: &Arc<dyn RunSessionHook>,
    close_hook: &mut Option<Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>>,
) -> Result<(), String> {
    check_aborted(run)?;

    let record = run.record();
    let messages = run
        .journal()
        .history(&record)
        .await
        .map_err(|error| error.to_string())?;

    // Re-check after loading history so Stop during history read never invokes executor (R2-5k).
    check_aborted(run)?;

    let request = ExecutionRequest {
        chat_id: record.chat_id.clone(),
        run_id: record.id.clone(),
        request_id: record.request_id.clone(),
        messages: messages.clone(),
        selection: record.selection.clone(),
        trigger: record.trigger.clone(),
        signal: run.abort_signal(),
    };

    let stream = executor
        .start(request)
        .await
        .map_err(|error| error.message)?;

    *close_hook = stream.on_close;

    consume_stream(run, stream.events, || {
        session_hook.on_first_output(&record, &messages);
    })
    .await?;

    run.update_record(|record| {
        if record.status == RunStatus::Running {
            record.status = RunStatus::Completed;
        }
    });

    Ok(())
}

async fn finalize_run(
    run: &Arc<RunHandle>,
    session_hook: &dyn RunSessionHook,
    close_hook: Option<Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>>,
) {
    if run.status() != RunStatus::Completed {
        settle_interrupted_run(run).await;
    }

    let mut record = run.record();
    record.finished_at = Some(now_ms());

    let save_result = run.journal().save(&mut record).await;
    let _ = run.journal().close().await;

    run.update_record(|current| {
        current.finished_at = record.finished_at;
        current.message_refs = record.message_refs;
    });

    match save_result {
        Ok(()) => {
            let snapshot = run.snapshot();
            let _ = session_hook.on_run_settled(&snapshot).await;
        }
        Err(error) => {
            run.update_record(|current| {
                current.status = RunStatus::Failed;
                current.error = Some(error.to_string());
            });
        }
    }

    if let Some(close) = close_hook {
        close().await;
    }
}

async fn settle_interrupted_run(run: &RunHandle) {
    let existing = run.events();

    for chunk in closing_chunks(&existing) {
        if run.publish_chunk(chunk).await.is_err() {
            return;
        }
    }

    let has_terminal = existing.iter().any(|c| {
        matches!(
            c.get("type").and_then(Value::as_str),
            Some("error" | "abort" | "finish")
        )
    });

    if !has_terminal {
        let record = run.record();
        let final_chunk = terminal_chunk(record.status, record.error.as_deref());
        let _ = run.publish_chunk(final_chunk).await;
    }
}
