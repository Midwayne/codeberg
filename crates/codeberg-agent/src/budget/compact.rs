//! Compaction trigger evaluation, request splitting, and history archiving.

use std::future::Future;

use thiserror::Error;

use super::clear::{CLEAR_TRIGGER, CURRENT_TURN_TRIGGER, SUMMARY_SOON};
use super::estimate::{canonical_json, estimate_message, estimate_request, estimate_tokens};
use super::plan::request_limits;
use super::profile::ModelProfile;
use super::types::{BudgetMessage, BudgetPart, BudgetRequest, BudgetRole};
use crate::context::{ContextError, ContextStore};

/// Errors returned by request budgeting and compaction.
#[derive(Debug, Error)]
pub enum BudgetError {
    #[error("The current request, instructions, tool schemas, or completion reservation exceed this model context. Narrow the request, lower reasoning effort, or use a larger context window.")]
    ContextExceeded,

    #[error("context store failure during compaction: {0}")]
    Context(#[from] ContextError),
}

impl BudgetError {
    /// Stable error code surfaced to callers and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ContextExceeded => "context_budget_exceeded",
            Self::Context(err) => err.code(),
        }
    }
}

/// Threshold action recommended for a request before sending it to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionDecision {
    WithinBudget,
    ClearEarlier,
    ClearCurrentTurn,
    SummarySoon,
    CompactNow,
}

/// Partition of non-system messages into archivable history and verbatim tail.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactSplit {
    pub older: Vec<BudgetMessage>,
    pub recent: Vec<BudgetMessage>,
}

/// Evaluate clearing and compaction triggers for `estimated` tokens against `ceiling`.
pub fn evaluate_compaction(estimated: usize, ceiling: usize) -> CompactionDecision {
    if ceiling == 0 || estimated > ceiling {
        return CompactionDecision::CompactNow;
    }

    let ratio = estimated as f64 / ceiling as f64;

    if ratio > SUMMARY_SOON {
        CompactionDecision::SummarySoon
    } else if ratio > CURRENT_TURN_TRIGGER {
        CompactionDecision::ClearCurrentTurn
    } else if ratio > CLEAR_TRIGGER {
        CompactionDecision::ClearEarlier
    } else {
        CompactionDecision::WithinBudget
    }
}

/// Split non-system messages into archivable `older` and verbatim `recent` slices.
pub fn split_request(body: &[BudgetMessage], allowance: usize) -> CompactSplit {
    let Some(user_idx) = body.iter().rposition(|m| m.role == BudgetRole::User) else {
        return CompactSplit {
            older: Vec::new(),
            recent: body.to_vec(),
        };
    };

    let recent = body[user_idx..].to_vec();
    let recent_tokens: usize = recent.iter().map(estimate_message).sum();

    if recent_tokens + 128 < allowance {
        return CompactSplit {
            older: body[..user_idx].to_vec(),
            recent,
        };
    }

    let assistant_idx = body.iter().rposition(|m| m.role == BudgetRole::Assistant);

    match assistant_idx {
        Some(idx) if idx > user_idx => {
            let mut older = body[..user_idx].to_vec();
            older.extend_from_slice(&body[user_idx + 1..idx]);

            let mut kept = vec![body[user_idx].clone()];
            kept.extend_from_slice(&body[idx..]);

            CompactSplit {
                older,
                recent: kept,
            }
        }
        _ => CompactSplit {
            older: body[..user_idx].to_vec(),
            recent,
        },
    }
}

/// Archive older turns to `store`, summarize via `summarize`, and fit within `target_budget`.
pub async fn archive_and_compact<F, Fut>(
    request: &BudgetRequest,
    profile: &ModelProfile,
    target_budget: Option<usize>,
    store: &ContextStore,
    summarize: F,
) -> Result<BudgetRequest, BudgetError>
where
    F: FnOnce(String, usize) -> Fut,
    Fut: Future<Output = Result<String, BudgetError>>,
{
    let budget = target_budget.unwrap_or_else(|| request_limits(request, profile).ceiling);
    let system: Vec<BudgetMessage> = request
        .prompt
        .iter()
        .filter(|m| m.role == BudgetRole::System)
        .cloned()
        .collect();
    let body: Vec<BudgetMessage> = request
        .prompt
        .iter()
        .filter(|m| m.role != BudgetRole::System)
        .cloned()
        .collect();

    let mut fixed_req = request.clone();
    fixed_req.prompt = system.clone();
    let fixed_tokens = estimate_request(&fixed_req);

    let split = split_request(&body, budget.saturating_sub(fixed_tokens));

    if split.older.is_empty() {
        return Err(BudgetError::ContextExceeded);
    }

    let transcript = split
        .older
        .iter()
        .map(|msg| {
            format!(
                "## {}\n{}",
                role_label(msg.role),
                canonical_json(&msg.content)
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let file = store.write_history(&transcript).await?;
    let archive = format!("<history_file>{}</history_file>", file.display());

    let recent_tokens: usize = split.recent.iter().map(estimate_message).sum();
    let room = budget
        .saturating_sub(fixed_tokens)
        .saturating_sub(recent_tokens);

    if room <= estimate_tokens(&archive) + 32 {
        return Err(BudgetError::ContextExceeded);
    }

    let summary_limit = (room / 2).clamp(1, 2_000);
    let summary = summarize(transcript, summary_limit).await?;
    let mut candidate = build_compacted_request(
        request,
        &system,
        &format!("<conversation_summary>\n{summary}\n</conversation_summary>\n{archive}"),
        &split.recent,
    );

    if estimate_request(&candidate) > budget {
        candidate = build_compacted_request(
            request,
            &system,
            &format!("[Older exchanges archived. Read with context_grep/context_read.]\n{archive}"),
            &split.recent,
        );
    }

    if estimate_request(&candidate) > budget {
        return Err(BudgetError::ContextExceeded);
    }

    Ok(candidate)
}

fn build_compacted_request(
    base: &BudgetRequest,
    system: &[BudgetMessage],
    marker_text: &str,
    recent: &[BudgetMessage],
) -> BudgetRequest {
    let mut prompt = system.to_vec();
    prompt.push(BudgetMessage {
        role: BudgetRole::User,
        content: vec![BudgetPart::Text {
            text: marker_text.to_owned(),
        }],
        provider_options: None,
    });
    prompt.extend_from_slice(recent);

    let mut next = base.clone();
    next.prompt = prompt;

    next
}

fn role_label(role: BudgetRole) -> &'static str {
    match role {
        BudgetRole::System => "system",
        BudgetRole::User => "user",
        BudgetRole::Assistant => "assistant",
        BudgetRole::Tool => "tool",
    }
}
