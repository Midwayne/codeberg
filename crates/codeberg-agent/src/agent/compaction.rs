//! Budget clearing and history compaction before each model step.

use std::sync::Arc;

use codeberg_llm::{LlmProvider, ModelRequest, ModelTarget};
use tokio_util::sync::CancellationToken;

pub use crate::agent::compaction_convert::to_budget_request;
use crate::agent::compaction_restore::from_budget_messages;
use crate::agent::error::AgentLoopError;
use crate::agent::history::summarize_within_window;
use crate::budget::{
    archive_and_compact, clear_old_tool_results, evaluate_compaction, request_limits, BudgetError,
    BudgetRequest, ClearOptions, CompactionDecision, ModelProfile, RequestUsage,
};
use crate::context::ContextStore;

/// Inputs needed to clear old tool outputs and compact history before a model step.
pub struct CompactionContext<'a> {
    pub profile: &'a ModelProfile,
    pub summary_profile: &'a ModelProfile,
    pub summary_provider: &'a Arc<dyn LlmProvider>,
    pub summary_target: &'a ModelTarget,
    pub context_store: Option<&'a ContextStore>,
    pub usage: &'a RequestUsage,
}

/// Clears stale tool results and compacts older exchanges when nearing the model ceiling.
///
/// Returns a prepared `ModelRequest` alongside the exact `BudgetRequest` used to calibrate
/// token estimates after the model step reports actual usage.
pub async fn prepare_compacted_request(
    req: &ModelRequest,
    ctx: &CompactionContext<'_>,
    forced_target: Option<usize>,
    cancel: &CancellationToken,
) -> Result<(ModelRequest, BudgetRequest), AgentLoopError> {
    let mut budget_req = to_budget_request(req);
    let limits = request_limits(&budget_req, ctx.profile);
    let target = forced_target.unwrap_or(limits.ceiling);

    let Some(store) = ctx.context_store else {
        return Ok((req.clone(), budget_req));
    };

    let estimated = ctx.usage.estimate(&budget_req);
    let decision = evaluate_compaction(estimated, target);

    if matches!(
        decision,
        CompactionDecision::ClearEarlier
            | CompactionDecision::ClearCurrentTurn
            | CompactionDecision::SummarySoon
            | CompactionDecision::CompactNow
    ) {
        let clear_opts = ClearOptions {
            earlier: Some(true),
            current_turn: !matches!(decision, CompactionDecision::ClearEarlier),
            ..ClearOptions::default()
        };

        budget_req = clear_old_tool_results(&budget_req, store, &clear_opts).await?;
    }

    let post_clear = ctx.usage.estimate(&budget_req);

    if post_clear > target || forced_target.is_some() {
        let summary_provider = Arc::clone(ctx.summary_provider);
        let summary_target = ctx.summary_target.clone();
        let chat_profile = ctx.profile.clone();
        let summary_profile = ctx.summary_profile.clone();
        let summary_cancel = cancel.clone();

        budget_req = archive_and_compact(
            &budget_req,
            ctx.profile,
            Some(target),
            store,
            move |transcript, limit| async move {
                summarize_within_window(
                    summary_provider.as_ref(),
                    &summary_target,
                    &chat_profile,
                    &summary_profile,
                    &transcript,
                    Some(limit),
                    &summary_cancel,
                )
                .await
                .map_err(|_| BudgetError::ContextExceeded)
            },
        )
        .await?;
    }

    let mut next_req = req.clone();
    next_req.messages = from_budget_messages(&budget_req.prompt, &req.system).1;

    Ok((next_req, budget_req))
}
