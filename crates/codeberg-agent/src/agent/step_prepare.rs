//! Model request assembly and budget-compaction overflow retry loop.

use std::borrow::Cow;
use std::sync::Arc;

use codeberg_llm::{CacheControl, LlmProvider, Message, ModelRequest, ModelTarget};
use tokio_util::sync::CancellationToken;

use crate::agent::compaction::{prepare_compacted_request, CompactionContext};
use crate::agent::deadline::{open_live_stream, LiveModelStream};
use crate::agent::error::AgentLoopError;
use crate::agent::options::{AgentLoopConfig, TurnOptions};
use crate::agent::step::StepContext;
use crate::agent::turn_budget::final_step_messages;
use crate::budget::{estimate_request, request_limits, BudgetRequest, BudgetRole, ModelProfile};
use crate::prompts::{
    cached_instructions, request_cache_options, with_conversation_cache, with_tier_reminder,
};
use crate::tools::{ToolRegistry, ToolSpec};

const OVERFLOW_SHRINK: &[f64] = &[0.7, 0.5, 0.35];

/// Builds a provider-ready `ModelRequest` with reminders, step budget, and cache markers.
pub(crate) fn build_model_request(
    step_number: usize,
    messages: &[Message],
    tools: &ToolRegistry,
    config: &AgentLoopConfig,
    turn: &TurnOptions,
    final_step: bool,
) -> ModelRequest {
    let reminded = with_tier_reminder(messages, config.tier);
    let budgeted =
        final_step_messages(step_number, config.max_steps, &reminded).unwrap_or(reminded);
    let cached_messages = with_conversation_cache(&budgeted, &config.profile);
    let system = if turn.stable_system.is_empty() && turn.dynamic_system.is_empty() {
        Vec::new()
    } else {
        cached_instructions(&turn.stable_system, &config.profile, &turn.dynamic_system)
    };

    let active_specs = if final_step {
        Vec::new()
    } else {
        let all_specs = tools.specs();

        match &config.active_tools_filter {
            Some(filter) => filter(&all_specs),
            None => all_specs,
        }
    };

    let tool_defs = active_specs
        .iter()
        .map(ToolSpec::to_llm_definition)
        .collect();
    let tool_names: Vec<&str> = active_specs.iter().map(|spec| spec.name.as_str()).collect();
    let cache_seed: Cow<'_, str> = match config.cache_key_seed.as_deref() {
        Some(seed) if !seed.is_empty() => Cow::Owned(format!("{seed}|{}", turn.stable_system)),
        _ => Cow::Borrowed(turn.stable_system.as_str()),
    };
    let cache_opts = request_cache_options(&cache_seed, &tool_names, &config.profile);
    let cache_control = cache_opts.as_ref().map(|_| CacheControl::Ephemeral24h);
    let prompt_cache_key = cache_opts.map(|opts| opts.prompt_cache_key);

    ModelRequest {
        target: config.target.clone(),
        system,
        messages: cached_messages,
        tools: tool_defs,
        reasoning_effort: config.reasoning_effort,
        max_tokens: config.max_output_tokens,
        temperature: config.temperature,
        response_format: None,
        cache_control,
        prompt_cache_key,
    }
}

/// Opens a live model stream, compacting and retrying on pre-output context overflow.
pub(crate) async fn open_with_budget_retry(
    base_req: &ModelRequest,
    ctx: &StepContext<'_>,
    summary_provider: &Arc<dyn LlmProvider>,
    summary_target: &ModelTarget,
    summary_profile: &ModelProfile,
    cancel: &CancellationToken,
) -> Result<(LiveModelStream, BudgetRequest), AgentLoopError> {
    let mut forced_target: Option<usize> = None;
    let mut rejected_size: usize = 0;
    let mut shrinks = OVERFLOW_SHRINK.iter().copied();

    loop {
        let calibrator = ctx.usage_calibrator.lock().await;
        let compaction_ctx = CompactionContext {
            profile: &ctx.config.profile,
            summary_profile,
            summary_provider,
            summary_target,
            context_store: ctx.config.context_store.as_deref(),
            checkpoints: ctx.checkpoints,
            usage: &calibrator,
        };

        let (prepared_req, prepared_budget) =
            prepare_compacted_request(base_req, &compaction_ctx, forced_target, cancel).await?;
        drop(calibrator);

        match open_live_stream(
            ctx.provider.as_ref(),
            &prepared_req,
            ctx.config.liveness,
            cancel,
        )
        .await
        {
            Ok(stream) => return Ok((stream, prepared_budget)),
            Err(err)
                if err.is_context_overflow()
                    && ctx.config.context_store.is_some()
                    && !cancel.is_cancelled() =>
            {
                let Some(shrink) = shrinks.next() else {
                    return Err(err);
                };

                let limits = request_limits(&prepared_budget, &ctx.config.profile);

                if rejected_size == 0 {
                    rejected_size = estimate_request(&prepared_budget);
                }

                let mut fixed_only = prepared_budget.clone();
                fixed_only
                    .prompt
                    .retain(|msg| msg.role == BudgetRole::System);
                let fixed_tokens = estimate_request(&fixed_only);
                let shrunk = fixed_tokens
                    + ((rejected_size.saturating_sub(fixed_tokens) as f64) * shrink).floor()
                        as usize;

                forced_target = Some(limits.ceiling.min(shrunk));
            }
            Err(err) => return Err(err),
        }
    }
}
