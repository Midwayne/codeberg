//! Compaction trigger evaluation and history/tail request splitting.

use super::clear::{CLEAR_TRIGGER, CURRENT_TURN_TRIGGER, SUMMARY_SOON};
use super::estimate::estimate_message;
use super::types::{BudgetMessage, BudgetRole};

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

/// Internal split plan tracking checkpoint tail count and optional preserved user index.
pub(super) struct SplitPlan {
    pub older: Vec<BudgetMessage>,
    pub recent: Vec<BudgetMessage>,
    pub tail: usize,
    pub preserve_user_in_body: Option<usize>,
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
    let plan = plan_split(body, allowance);

    CompactSplit {
        older: plan.older,
        recent: plan.recent,
    }
}

pub(super) fn plan_split(body: &[BudgetMessage], allowance: usize) -> SplitPlan {
    let Some(user_idx) = body.iter().rposition(|m| m.role == BudgetRole::User) else {
        return SplitPlan {
            older: Vec::new(),
            recent: body.to_vec(),
            tail: body.len(),
            preserve_user_in_body: None,
        };
    };

    let recent = body[user_idx..].to_vec();
    let recent_tokens: usize = recent.iter().map(estimate_message).sum();

    if recent_tokens + 128 < allowance {
        return SplitPlan {
            older: body[..user_idx].to_vec(),
            tail: recent.len(),
            recent,
            preserve_user_in_body: None,
        };
    }

    let assistant_idx = body.iter().rposition(|m| m.role == BudgetRole::Assistant);

    match assistant_idx {
        Some(idx) if idx > user_idx => {
            let mut older = body[..user_idx].to_vec();
            older.extend_from_slice(&body[user_idx + 1..idx]);

            let mut kept = vec![body[user_idx].clone()];
            kept.extend_from_slice(&body[idx..]);

            SplitPlan {
                older,
                recent: kept,
                tail: body.len() - idx,
                preserve_user_in_body: Some(user_idx),
            }
        }
        _ => SplitPlan {
            older: body[..user_idx].to_vec(),
            tail: recent.len(),
            recent,
            preserve_user_in_body: None,
        },
    }
}
