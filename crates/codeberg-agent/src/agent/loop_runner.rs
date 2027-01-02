//! Multi-step `AgentLoop` runner orchestrating model steps, tool batches, and stream lifecycle.

use std::sync::Arc;
use std::time::Instant;

use codeberg_llm::{FinishReason, LlmProvider, Message};
use tokio::sync::{mpsc, Mutex};
use tokio_util::sync::CancellationToken;

use crate::agent::error::AgentLoopError;
use crate::agent::evidence::EvidenceLedger;
use crate::agent::loop_emit::{emit_tool_results, finalize_turn};
use crate::agent::options::{AgentLoopConfig, TurnOptions};
use crate::agent::parallel_tools::{execute_tool_batch, ExecutedToolCall, ToolBatchOptions};
use crate::agent::results::{AgentEventSink, AgentRunResult, StepUsage, ToolObservation};
use crate::agent::step::{run_step, StepContext};
use crate::agent::turn_budget::is_final_step;
use crate::budget::{RequestCheckpoints, RequestUsage};
use crate::stream_v1::UiStreamChunk;
use crate::subagents::SUBAGENT_TOOL_NAMES;
use crate::tools::{ToolOutcome, ToolRegistry};

/// Multi-step agent loop executing against any `LlmProvider` and `ToolRegistry`.
pub struct AgentLoop {
    provider: Arc<dyn LlmProvider>,
    tools: ToolRegistry,
    config: AgentLoopConfig,
    usage_calibrator: Arc<Mutex<RequestUsage>>,
    checkpoints: Option<Arc<RequestCheckpoints>>,
    ledger: Arc<Mutex<EvidenceLedger>>,
}

impl AgentLoop {
    /// Creates a new `AgentLoop` with deterministic tool ordering from `ToolRegistry`.
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        tools: ToolRegistry,
        config: AgentLoopConfig,
    ) -> Self {
        let checkpoints = config.context_store.as_ref().map(|store| {
            let policy = format!(
                "{}|{}|{:?}",
                config.profile.provider, config.profile.model_id, config.profile.working_window
            );
            Arc::new(RequestCheckpoints::new(Arc::clone(store), &policy))
        });

        Self {
            provider,
            tools,
            config,
            usage_calibrator: Arc::new(Mutex::new(RequestUsage::default())),
            checkpoints,
            ledger: Arc::new(Mutex::new(EvidenceLedger::default())),
        }
    }

    /// Returns a reference to the loop configuration.
    pub fn config(&self) -> &AgentLoopConfig {
        &self.config
    }

    /// Returns a handle to the shared evidence ledger across turns.
    pub fn ledger(&self) -> Arc<Mutex<EvidenceLedger>> {
        Arc::clone(&self.ledger)
    }

    /// Runs a multi-step turn from `history`, streaming chunks and observations into `sink`.
    pub async fn run_turn(
        &self,
        mut messages: Vec<Message>,
        turn: TurnOptions,
        sink: &dyn AgentEventSink,
        progress_tx: Option<mpsc::Sender<UiStreamChunk>>,
        cancel: CancellationToken,
    ) -> Result<AgentRunResult, AgentLoopError> {
        let turn_started = Instant::now();

        if let Some(rendered) = self.ledger.lock().await.render() {
            let insert_at = messages.len().saturating_sub(1);
            messages.insert(insert_at, Message::user_text(rendered));
        }

        if self.config.emit_start_and_finish {
            sink.on_chunk(UiStreamChunk::Start {
                message_id: turn.message_id.clone(),
                message_metadata: None,
            })
            .await;
        }

        let mut step_usages: Vec<StepUsage> = Vec::new();
        let mut step_outputs: Vec<usize> = Vec::new();
        let mut tool_observations: Vec<ToolObservation> = Vec::new();
        let mut full_text = String::new();
        let mut finish_reason = FinishReason::Stop;
        let mut cancelled = false;
        let mut steps_run = 0usize;

        loop {
            if let Some(tracker) = &self.config.proactive_tracker {
                tracker.note_turn_usage(&step_outputs);
            }

            if cancel.is_cancelled() {
                cancelled = true;
                break;
            }

            let step_number = steps_run;
            steps_run += 1;
            sink.on_chunk(UiStreamChunk::StartStep).await;

            let step_ctx = StepContext {
                step_number,
                provider: &self.provider,
                tools: &self.tools,
                config: &self.config,
                turn: &turn,
                usage_calibrator: &self.usage_calibrator,
                checkpoints: self.checkpoints.as_deref(),
                sink,
            };

            let step = match run_step(&messages, &step_ctx, &cancel).await {
                Ok(outcome) => outcome,
                Err(AgentLoopError::Cancelled) => {
                    sink.on_chunk(UiStreamChunk::FinishStep).await;
                    cancelled = true;
                    break;
                }
                Err(err) => {
                    sink.on_chunk(UiStreamChunk::Error {
                        error_text: format!("{}: {err}", err.code()),
                    })
                    .await;
                    sink.on_chunk(UiStreamChunk::FinishStep).await;
                    return Err(err);
                }
            };

            full_text.push_str(&step.text);
            finish_reason = step.finish_reason;

            if let Some(usage) = step.usage {
                step_outputs.push(usage.usage.output_tokens as usize);
                sink.on_step_usage(usage.clone()).await;
                step_usages.push(usage);
            }

            if !step.content.is_empty() {
                messages.push(Message::assistant(step.content));
            }

            if step.cancelled {
                sink.on_chunk(UiStreamChunk::FinishStep).await;
                cancelled = true;
                break;
            }

            let has_tools =
                !step.tool_calls.is_empty() && !is_final_step(step_number, self.config.max_steps);

            if !has_tools {
                sink.on_chunk(UiStreamChunk::FinishStep).await;
                break;
            }

            let batch_opts = ToolBatchOptions {
                step_number,
                project_id: turn.project_id.clone(),
                chat_id: turn.chat_id.clone(),
                run_id: turn.run_id.clone(),
                timeout: self.config.tool_timeout,
                max_concurrency: self.config.max_tool_concurrency,
                context_store: self.config.context_store.clone(),
                tool_output_limit: self.config.tool_output_limit,
                progress_tx: progress_tx.clone(),
            };

            let executed =
                execute_tool_batch(&self.tools, step.tool_calls, &batch_opts, &cancel).await;
            let ended_by_sleep = sleep_ended_turn(&executed);

            emit_tool_results(executed, &mut messages, &mut tool_observations, sink).await;
            sink.on_chunk(UiStreamChunk::FinishStep).await;

            if cancel.is_cancelled() {
                cancelled = true;
                break;
            }

            if ended_by_sleep {
                break;
            }
        }

        let total_ms = turn_started.elapsed().as_millis() as u64;

        Ok(finalize_turn(
            cancelled,
            self.config.emit_start_and_finish,
            finish_reason,
            full_text,
            messages,
            steps_run,
            step_usages,
            tool_observations,
            total_ms,
            sink,
        )
        .await)
    }
}

fn sleep_ended_turn(executed: &[ExecutedToolCall]) -> bool {
    let slept = executed.iter().any(|entry| {
        entry.call.name == "sleep_agent"
            && matches!(
                &entry.outcome,
                ToolOutcome::Ok { output, .. }
                    if output.get("sleeping").and_then(serde_json::Value::as_bool) == Some(true)
            )
    });

    if !slept {
        return false;
    }

    let ran_subagents = executed
        .iter()
        .any(|entry| SUBAGENT_TOOL_NAMES.contains(&entry.call.name.as_str()));

    !ran_subagents
}
