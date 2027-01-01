//! Bounded-concurrency parallel tool execution with timeout, spilling, and ordered outputs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::future::join_all;
use serde_json::Value;
use tokio::sync::{mpsc, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::agent::parallel_observe::{
    apply_context_spilling, build_observation, cancelled_result, format_duration,
};
use crate::agent::results::ToolObservation;
use crate::context::ContextStore;
use crate::stream_v1::UiStreamChunk;
use crate::tools::{ToolCallContext, ToolOutcome, ToolRegistry};

const UNBOUNDED_TOOLS: &[&str] = &[
    "run_script",
    "browser_task",
    "start_background_tool",
    "background_tool_status",
    "cancel_background_tool",
    "sleep_agent",
    "list_background_tools",
];

/// One tool invocation requested by the model during a step.
#[derive(Debug, Clone)]
pub struct PendingToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Completed outcome and metadata for a single tool invocation.
#[derive(Debug, Clone)]
pub struct ExecutedToolCall {
    pub call: PendingToolCall,
    pub outcome: ToolOutcome,
    pub observation: ToolObservation,
}

/// Execution settings shared across all tool calls in one batch.
#[derive(Clone)]
pub struct ToolBatchOptions {
    pub step_number: usize,
    pub project_id: Option<String>,
    pub chat_id: Option<String>,
    pub run_id: Option<String>,
    pub timeout: Option<Duration>,
    pub max_concurrency: usize,
    pub context_store: Option<Arc<ContextStore>>,
    pub tool_output_limit: Option<usize>,
    pub progress_tx: Option<mpsc::Sender<UiStreamChunk>>,
}

/// Executes `calls` concurrently up to `opts.max_concurrency`, preserving input order.
pub async fn execute_tool_batch(
    registry: &ToolRegistry,
    calls: Vec<PendingToolCall>,
    opts: &ToolBatchOptions,
    parent_cancel: &CancellationToken,
) -> Vec<ExecutedToolCall> {
    let permits = opts.max_concurrency.max(1);
    let semaphore = Arc::new(Semaphore::new(permits));

    let futures = calls.into_iter().map(|call| {
        let registry = registry.clone();
        let opts = opts.clone();
        let semaphore = Arc::clone(&semaphore);
        let cancel = parent_cancel.clone();

        async move {
            let _permit = match semaphore.acquire_owned().await {
                Ok(permit) => permit,
                Err(_) => return cancelled_result(call, opts.step_number, 0),
            };

            execute_one(&registry, call, &opts, &cancel).await
        }
    });

    join_all(futures).await
}

async fn execute_one(
    registry: &ToolRegistry,
    call: PendingToolCall,
    opts: &ToolBatchOptions,
    parent_cancel: &CancellationToken,
) -> ExecutedToolCall {
    let started = Instant::now();

    if parent_cancel.is_cancelled() {
        return cancelled_result(call, opts.step_number, 0);
    }

    let child_cancel = parent_cancel.child_token();
    let ctx = ToolCallContext {
        tool_call_id: call.id.clone(),
        project_id: opts.project_id.clone(),
        chat_id: opts.chat_id.clone(),
        run_id: opts.run_id.clone(),
        cancel: child_cancel.clone(),
        progress_tx: opts.progress_tx.clone(),
        context_store: opts.context_store.clone(),
    };

    let tool_timeout = opts
        .timeout
        .filter(|_| !UNBOUNDED_TOOLS.contains(&call.name.as_str()));

    let raw_outcome = run_with_timeout(
        registry,
        &call.name,
        call.arguments.clone(),
        &ctx,
        tool_timeout,
        parent_cancel,
        &child_cancel,
    )
    .await;

    let (outcome, spilled) = apply_context_spilling(
        raw_outcome,
        &call,
        opts.context_store.as_deref(),
        opts.tool_output_limit,
    )
    .await;

    let duration_ms = started.elapsed().as_millis() as u64;
    let observation = build_observation(&call, &outcome, opts.step_number, duration_ms, spilled);

    ExecutedToolCall {
        call,
        outcome,
        observation,
    }
}

async fn run_with_timeout(
    registry: &ToolRegistry,
    name: &str,
    args: Value,
    ctx: &ToolCallContext,
    timeout: Option<Duration>,
    parent_cancel: &CancellationToken,
    child_cancel: &CancellationToken,
) -> ToolOutcome {
    let exec = registry.execute(name, args, ctx);

    match timeout {
        None => tokio::select! {
            biased;
            () = parent_cancel.cancelled() => {
                child_cancel.cancel();
                ToolOutcome::error("cancelled", format!("{name} was cancelled."))
            }
            outcome = exec => outcome,
        },
        Some(limit) => tokio::select! {
            biased;
            () = parent_cancel.cancelled() => {
                child_cancel.cancel();
                ToolOutcome::error("cancelled", format!("{name} was cancelled."))
            }
            () = tokio::time::sleep(limit) => {
                child_cancel.cancel();
                ToolOutcome::error(
                    "tool_timeout",
                    format!(
                        "{name} did not finish within {} and was stopped. Its outcome is uncertain; check before calling it again, and use start_background_tool for calls that need longer.",
                        format_duration(limit)
                    ),
                )
            }
            outcome = exec => outcome,
        },
    }
}
