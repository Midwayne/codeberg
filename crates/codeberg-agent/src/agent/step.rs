//! Single model-step streaming, usage calibration, and partial abort handling.

use std::sync::Arc;
use std::time::Instant;

use codeberg_llm::{estimate_cost_usd, ContentBlock, FinishReason, LlmProvider, Message};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::agent::error::AgentLoopError;
use crate::agent::options::{AgentLoopConfig, TurnOptions};
use crate::agent::parallel_tools::PendingToolCall;
use crate::agent::results::{AgentEventSink, StepUsage};
use crate::agent::step_fold::StreamFold;
use crate::agent::step_prepare::{build_model_request, open_with_budget_retry};
use crate::agent::turn_budget::is_final_step;
use crate::budget::{
    context_report, ModelUsage, RequestCheckpoints, RequestUsage, SystemDescription,
};
use crate::tools::ToolRegistry;

/// Result of executing one model generation step.
pub struct StepOutcome {
    pub content: Vec<ContentBlock>,
    pub text: String,
    pub tool_calls: Vec<PendingToolCall>,
    pub finish_reason: FinishReason,
    pub usage: Option<StepUsage>,
    pub cancelled: bool,
    pub response_time_ms: u64,
}

/// Shared execution inputs passed to `run_step`.
pub struct StepContext<'a> {
    pub step_number: usize,
    pub provider: &'a Arc<dyn LlmProvider>,
    pub tools: &'a ToolRegistry,
    pub config: &'a AgentLoopConfig,
    pub turn: &'a TurnOptions,
    pub usage_calibrator: &'a Arc<Mutex<RequestUsage>>,
    pub checkpoints: Option<&'a RequestCheckpoints>,
    pub sink: &'a dyn AgentEventSink,
}

/// Executes one model step with compaction, caching, liveness watchdog, and streaming.
pub async fn run_step(
    messages: &[Message],
    ctx: &StepContext<'_>,
    cancel: &CancellationToken,
) -> Result<StepOutcome, AgentLoopError> {
    let started = Instant::now();
    let final_step = is_final_step(ctx.step_number, ctx.config.max_steps);
    let base_req = build_model_request(
        ctx.step_number,
        messages,
        ctx.tools,
        ctx.config,
        ctx.turn,
        final_step,
    );

    let summary_provider = ctx.config.summary_provider.as_ref().unwrap_or(ctx.provider);
    let summary_target = ctx
        .config
        .summary_target
        .as_ref()
        .unwrap_or(&ctx.config.target);
    let summary_profile = ctx
        .config
        .summary_profile
        .as_ref()
        .unwrap_or(&ctx.config.profile);

    let (mut live_stream, prepared_budget) = open_with_budget_retry(
        &base_req,
        ctx,
        summary_provider,
        summary_target,
        summary_profile,
        cancel,
    )
    .await?;

    let mut fold = StreamFold::default();
    let mut streamed_chars = 0usize;
    let mut cancelled = false;

    loop {
        match live_stream.next_event(cancel).await {
            Ok(Some(event)) => {
                if let Some(tracker) = &ctx.config.proactive_tracker {
                    tracker.record_stream_event(&event, &mut streamed_chars);
                }

                fold.apply(event, ctx.sink).await;
            }
            Ok(None) => break,
            Err(AgentLoopError::Cancelled) => {
                cancelled = true;
                break;
            }
            Err(err) => {
                live_stream.abort();
                fold.close_open_blocks(ctx.sink).await;
                return Err(err);
            }
        }
    }

    if cancelled {
        live_stream.abort();
    }

    fold.close_open_blocks(ctx.sink).await;

    let response_time_ms = started.elapsed().as_millis() as u64;
    let model_usage = fold.usage.as_ref().map(|token_usage| ModelUsage {
        input_total: Some(token_usage.input_tokens as usize),
        cache_read: Some(token_usage.cache_read_tokens as usize),
        cache_write: Some(token_usage.cache_write_tokens as usize),
        output_total: Some(token_usage.output_tokens as usize),
    });

    if let Some(usage) = &model_usage {
        let mut guard = ctx.usage_calibrator.lock().await;
        guard.record(&prepared_budget, usage);
    }

    if let Some(on_report) = &ctx.config.on_context_report {
        let sys_desc = SystemDescription {
            stable: ctx.turn.stable_system.clone(),
            context: ctx.turn.dynamic_system.clone(),
        };
        let report = context_report(
            &prepared_budget,
            &ctx.config.profile,
            &ctx.config.model_spec,
            &sys_desc,
            model_usage.as_ref(),
        );
        on_report(report);
    }

    let step_usage = fold.usage.map(|token_usage| {
        let cost_usd = ctx
            .config
            .pricing
            .as_ref()
            .and_then(|pricing| estimate_cost_usd(&token_usage, pricing));

        StepUsage {
            step_number: ctx.step_number,
            model_spec: ctx.config.model_spec.clone(),
            usage: token_usage,
            cost_usd,
            finish_reason: fold.finish_reason,
            response_time_ms,
        }
    });

    Ok(StepOutcome {
        content: fold.content,
        text: fold.full_text,
        tool_calls: fold.tool_calls,
        finish_reason: fold.finish_reason,
        usage: step_usage,
        cancelled,
        response_time_ms,
    })
}
