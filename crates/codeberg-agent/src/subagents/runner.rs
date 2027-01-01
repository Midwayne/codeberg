//! Parallel subagent runtime and non-blocking progress snapshot pump.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use tokio::time::Instant;

use crate::tools::core::{ToolCallContext, ToolRegistry};

use super::config::{SubagentConfig, SubagentError};
use super::driver::StepDriver;
use super::interrupted::mark_interrupted_reports;
use super::progress::{emit_progress_chunk, ProgressBoard, SubagentProgressHandle};
use super::report::{preview_once, SubagentReport, SubagentStatus};
use super::roles::RoleCatalog;
use super::session_exec::{save_interrupted_transcript, send_to_session};
use super::store::{SubagentScopes, SubagentSession, SubagentStore, DEFAULT_MAX_CHAT_SCOPES};

/// Shared subagent runtime dependencies passed to subagent `ToolExecutor`s.
pub struct SubagentRuntime {
    pub config: SubagentConfig,
    pub role_catalog: RoleCatalog,
    pub driver: Arc<dyn StepDriver>,
    pub base_tools: ToolRegistry,
    pub scopes: Arc<SubagentScopes>,
    pub current_depth: usize,
}

impl SubagentRuntime {
    /// Builds a runtime using default `RoleCatalog`, depth `0`, and scoped concurrency gates.
    pub fn new(
        config: SubagentConfig,
        driver: Arc<dyn StepDriver>,
        base_tools: ToolRegistry,
    ) -> Self {
        let scopes = Arc::new(SubagentScopes::new(
            config.max_concurrent,
            DEFAULT_MAX_CHAT_SCOPES,
        ));

        Self {
            config,
            role_catalog: RoleCatalog::new(),
            driver,
            base_tools,
            scopes,
            current_depth: 0,
        }
    }

    /// Overrides the nesting depth at which this runtime executes.
    pub fn with_depth(mut self, depth: usize) -> Self {
        self.current_depth = depth;
        self
    }

    /// Overrides the role catalog to register custom roles.
    pub fn with_role_catalog(mut self, catalog: RoleCatalog) -> Self {
        self.role_catalog = catalog;
        self
    }
}

/// One queued or follow-up subagent invocation.
pub struct SubagentTurn {
    pub session: SubagentSession,
    pub input: String,
}

/// Runs `turns` concurrently while streaming throttled `data-subagent-progress` chunks.
pub async fn run_turns_with_progress(
    runtime: Arc<SubagentRuntime>,
    store: Arc<SubagentStore>,
    turns: Vec<SubagentTurn>,
    ctx: &ToolCallContext,
) -> Result<Vec<SubagentReport>, SubagentError> {
    if !runtime.config.enabled {
        return Err(SubagentError::Disabled);
    }

    if runtime.current_depth + 1 > runtime.config.max_depth {
        return Err(SubagentError::DepthExceeded {
            current: runtime.current_depth + 1,
            max_depth: runtime.config.max_depth,
        });
    }

    let initial: Vec<SubagentReport> = turns
        .iter()
        .map(|turn| {
            SubagentReport::queued(
                turn.session.id.clone(),
                turn.session.description.clone(),
                turn.session.role.clone(),
            )
        })
        .collect();

    let board = Arc::new(ProgressBoard::new(initial));
    let mut sent_full = HashSet::new();
    let initial_snap = preview_snapshot(&board.snapshot(), &mut sent_full);
    emit_progress_chunk(ctx.progress_tx.as_ref(), &ctx.tool_call_id, &initial_snap).await;

    let session_ids: Vec<String> = turns.iter().map(|t| t.session.id.clone()).collect();
    let futures = turns.into_iter().enumerate().map(|(index, turn)| {
        let rt = Arc::clone(&runtime);
        let st = Arc::clone(&store);
        let bd = Arc::clone(&board);
        let handle = SubagentProgressHandle::new(index, Arc::clone(&bd));
        let call_ctx = ctx.clone();

        async move {
            let result =
                send_to_session(&rt, &st, &turn.session.id, turn.input, &call_ctx, &handle).await;

            if let Ok(ref report) = result {
                bd.replace(index, report.clone());
            }

            result
        }
    });

    let mut work = Box::pin(join_all(futures));
    let interval = Duration::from_millis(runtime.config.progress_interval_ms.max(10));
    let mut next_emit = Instant::now();
    let mut dirty = false;

    let results = loop {
        tokio::select! {
            biased;
            () = ctx.cancel.cancelled() => {
                drop(work);
                let settled = mark_interrupted_reports(&board.snapshot());
                persist_unfinished(&store, &session_ids, &settled, ctx).await;
                emit_progress_chunk(ctx.progress_tx.as_ref(), &ctx.tool_call_id, &settled).await;
                return Err(SubagentError::Cancelled);
            }
            finished = &mut work => break finished,
            () = board.notified() => {
                let now = Instant::now();

                if now >= next_emit {
                    let snap = preview_snapshot(&board.snapshot(), &mut sent_full);
                    emit_progress_chunk(ctx.progress_tx.as_ref(), &ctx.tool_call_id, &snap).await;
                    next_emit = now + interval;
                    dirty = false;
                } else {
                    dirty = true;
                }
            }
            () = tokio::time::sleep_until(next_emit), if dirty => {
                let snap = preview_snapshot(&board.snapshot(), &mut sent_full);
                emit_progress_chunk(ctx.progress_tx.as_ref(), &ctx.tool_call_id, &snap).await;
                next_emit = Instant::now() + interval;
                dirty = false;
            }
        }
    };

    let mut reports = Vec::with_capacity(results.len());

    for item in results {
        match item {
            Ok(report) => reports.push(report),
            Err(SubagentError::Cancelled) => {
                let settled = mark_interrupted_reports(&board.snapshot());
                emit_progress_chunk(ctx.progress_tx.as_ref(), &ctx.tool_call_id, &settled).await;
                return Err(SubagentError::Cancelled);
            }
            Err(err) => return Err(err),
        }
    }

    emit_progress_chunk(ctx.progress_tx.as_ref(), &ctx.tool_call_id, &reports).await;

    Ok(reports)
}

async fn persist_unfinished(
    store: &SubagentStore,
    session_ids: &[String],
    settled: &[SubagentReport],
    ctx: &ToolCallContext,
) {
    for (id, report) in session_ids.iter().zip(settled) {
        if report.status == SubagentStatus::Failed && report.error.is_some() {
            if let Some(session) = store.get(id) {
                save_interrupted_transcript(ctx, Some(&session)).await;
            }
        }
    }
}

fn preview_snapshot(
    items: &[SubagentReport],
    sent_full: &mut HashSet<String>,
) -> Vec<SubagentReport> {
    items
        .iter()
        .map(|item| preview_once(item, sent_full))
        .collect()
}
