//! Budget clearing and history compaction before each model step.

use std::collections::HashMap;
use std::sync::Arc;

use codeberg_llm::{LlmProvider, ModelRequest, ModelTarget};
use tokio_util::sync::CancellationToken;

pub use crate::agent::compaction_convert::to_budget_request;
use crate::agent::compaction_restore::from_budget_messages;
use crate::agent::error::AgentLoopError;
use crate::agent::history::summarize_within_window;
use crate::budget::{
    clear_old_tool_results, compact_request_with_checkpoint, evaluate_compaction, request_limits,
    BudgetMessage, BudgetPart, BudgetRequest, BudgetRole, ClearOptions, CompactionDecision,
    ModelProfile, RequestCheckpoints, RequestUsage,
};
use crate::context::ContextStore;
use crate::prompts::with_conversation_cache;

const ARCHIVED_FALLBACK_SUMMARY: &str =
    "Earlier work is archived. Recover details with context_grep and context_read.";

/// Inputs needed to clear old tool outputs and compact history before a model step.
pub struct CompactionContext<'a> {
    pub profile: &'a ModelProfile,
    pub summary_profile: &'a ModelProfile,
    pub summary_provider: &'a Arc<dyn LlmProvider>,
    pub summary_target: &'a ModelTarget,
    pub context_store: Option<&'a ContextStore>,
    pub checkpoints: Option<&'a RequestCheckpoints>,
    pub usage: &'a RequestUsage,
}

/// Clears stale tool results and compacts older exchanges when nearing the model ceiling.
///
/// Returns `(req.clone(), budget_req)` untouched when neither checkpoint restoration, clearing,
/// nor compaction modified the prompt, preserving all transport metadata and signatures.
pub async fn prepare_compacted_request(
    req: &ModelRequest,
    ctx: &CompactionContext<'_>,
    forced_target: Option<usize>,
    cancel: &CancellationToken,
) -> Result<(ModelRequest, BudgetRequest), AgentLoopError> {
    let original_budget = to_budget_request(req);
    let limits = request_limits(&original_budget, ctx.profile);
    let target = forced_target.unwrap_or(limits.ceiling);

    let Some(store) = ctx.context_store else {
        return Ok((req.clone(), original_budget));
    };

    let estimated = ctx.usage.estimate(&original_budget);
    let decision = evaluate_compaction(estimated, target);

    let cleared_budget = if matches!(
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

        clear_old_tool_results(&original_budget, store, &clear_opts).await?
    } else {
        original_budget.clone()
    };

    let (to_cleared, to_original) = pair_cleared_tool_messages(&original_budget, &cleared_budget);

    let mut budget_req = match ctx.checkpoints {
        Some(checkpoints) => {
            let restored = checkpoints.restore(&original_budget).await;
            remap_tool_messages(&restored, &to_cleared)
        }
        None => cleared_budget,
    };

    let post_clear = ctx.usage.estimate(&budget_req);

    if post_clear > target || forced_target.is_some() {
        let pre_compact = budget_req.clone();
        let summary_provider = Arc::clone(ctx.summary_provider);
        let summary_target = ctx.summary_target.clone();
        let chat_profile = ctx.profile.clone();
        let summary_profile = ctx.summary_profile.clone();
        let summary_cancel = cancel.clone();

        let compacted = compact_request_with_checkpoint::<AgentLoopError, _, _>(
            &pre_compact,
            ctx.profile,
            Some(target),
            store,
            move |transcript, limit| async move {
                match summarize_within_window(
                    summary_provider.as_ref(),
                    &summary_target,
                    &chat_profile,
                    &summary_profile,
                    &transcript,
                    Some(limit),
                    &summary_cancel,
                )
                .await
                {
                    Ok(summary) => Ok(summary),
                    Err(AgentLoopError::Cancelled) => Err(AgentLoopError::Cancelled),
                    Err(err)
                        if matches!(err, AgentLoopError::IncompleteSummary)
                            || err.is_context_overflow() =>
                    {
                        Ok(ARCHIVED_FALLBACK_SUMMARY.to_owned())
                    }
                    Err(err) => Err(err),
                }
            },
        )
        .await?;

        if let (Some(checkpoints), Some(checkpoint)) = (ctx.checkpoints, compacted.checkpoint) {
            let save_req = remap_tool_messages(&pre_compact, &to_original);
            checkpoints.save(&save_req, &checkpoint).await;
        }

        budget_req = compacted.request;
    }

    if budget_req.prompt == original_budget.prompt {
        return Ok((req.clone(), budget_req));
    }

    let mut next_req = req.clone();
    let (_, restored_messages) = from_budget_messages(&budget_req.prompt, &req.system);
    next_req.messages = with_conversation_cache(&restored_messages, ctx.profile);

    Ok((next_req, budget_req))
}

fn tool_message_key(msg: &BudgetMessage) -> Option<Vec<String>> {
    if msg.role != BudgetRole::Tool {
        return None;
    }

    let ids: Vec<String> = msg
        .content
        .iter()
        .filter_map(|part| match part {
            BudgetPart::ToolResult { tool_call_id, .. } => Some(tool_call_id.clone()),
            _ => None,
        })
        .collect();

    (!ids.is_empty()).then_some(ids)
}

fn pair_cleared_tool_messages(
    original: &BudgetRequest,
    cleared: &BudgetRequest,
) -> (
    HashMap<Vec<String>, BudgetMessage>,
    HashMap<Vec<String>, BudgetMessage>,
) {
    let mut to_cleared = HashMap::new();
    let mut to_original = HashMap::new();

    if original.prompt.len() != cleared.prompt.len() {
        return (to_cleared, to_original);
    }

    for (orig, clr) in original.prompt.iter().zip(cleared.prompt.iter()) {
        if orig == clr {
            continue;
        }

        if let Some(key) = tool_message_key(orig) {
            to_cleared.insert(key.clone(), clr.clone());
            to_original.insert(key, orig.clone());
        }
    }

    (to_cleared, to_original)
}

fn remap_tool_messages(
    request: &BudgetRequest,
    replacements: &HashMap<Vec<String>, BudgetMessage>,
) -> BudgetRequest {
    if replacements.is_empty() {
        return request.clone();
    }

    let mut next = request.clone();
    next.prompt = request
        .prompt
        .iter()
        .map(|msg| {
            tool_message_key(msg)
                .and_then(|key| replacements.get(&key).cloned())
                .unwrap_or_else(|| msg.clone())
        })
        .collect();

    next
}
