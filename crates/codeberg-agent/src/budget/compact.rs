//! Compaction trigger evaluation, request splitting, and history archiving.

use std::future::Future;

use thiserror::Error;

use super::checkpoints::RequestCheckpoint;
use super::estimate::{canonical_json, estimate_message, estimate_request, estimate_tokens};
use super::plan::request_limits;
use super::profile::ModelProfile;
use super::split::{plan_split, SplitPlan};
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

/// Output of compaction including the optional reusable prefix checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactedRequest {
    pub request: BudgetRequest,
    pub checkpoint: Option<RequestCheckpoint>,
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
    let compacted = compact_request_with_checkpoint::<BudgetError, _, _>(
        request,
        profile,
        target_budget,
        store,
        summarize,
    )
    .await?;

    Ok(compacted.request)
}

/// Archive older turns, summarize with caller error propagation, and return checkpoint metadata.
pub async fn compact_request_with_checkpoint<E, F, Fut>(
    request: &BudgetRequest,
    profile: &ModelProfile,
    target_budget: Option<usize>,
    store: &ContextStore,
    summarize: F,
) -> Result<CompactedRequest, E>
where
    E: From<BudgetError>,
    F: FnOnce(String, usize) -> Fut,
    Fut: Future<Output = Result<String, E>>,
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

    let split = plan_split(&body, budget.saturating_sub(fixed_tokens));

    if split.older.is_empty() {
        return Err(BudgetError::ContextExceeded.into());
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
    let file = store
        .write_history(&transcript)
        .await
        .map_err(BudgetError::from)?;
    let archive = format!("<history_file>{}</history_file>", file.display());

    let recent_tokens: usize = split.recent.iter().map(estimate_message).sum();
    let room = budget
        .saturating_sub(fixed_tokens)
        .saturating_sub(recent_tokens);

    if room <= estimate_tokens(&archive) + 32 {
        return Err(BudgetError::ContextExceeded.into());
    }

    let summary_limit = (room / 2).clamp(1, 2_000);
    let summary = summarize(transcript, summary_limit).await?;
    let mut marker_text =
        format!("<conversation_summary>\n{summary}\n</conversation_summary>\n{archive}");
    let mut candidate = build_compacted_request(request, &system, &marker_text, &split.recent);

    if estimate_request(&candidate) > budget {
        marker_text =
            format!("[Older exchanges archived. Read with context_grep/context_read.]\n{archive}");
        candidate = build_compacted_request(request, &system, &marker_text, &split.recent);
    }

    if estimate_request(&candidate) > budget {
        return Err(BudgetError::ContextExceeded.into());
    }

    let checkpoint = build_checkpoint(request, &system, &split, &marker_text);

    Ok(CompactedRequest {
        request: candidate,
        checkpoint,
    })
}

fn build_checkpoint(
    request: &BudgetRequest,
    system: &[BudgetMessage],
    split: &SplitPlan,
    marker_text: &str,
) -> Option<super::checkpoints::RequestCheckpoint> {
    let leading_system = request
        .prompt
        .iter()
        .take(system.len())
        .all(|msg| msg.role == BudgetRole::System);

    if !leading_system || request.prompt.len() <= split.tail {
        return None;
    }

    let count = request.prompt.len() - split.tail;
    let preserve_user = split.preserve_user_in_body.map(|idx| system.len() + idx);
    let marker = BudgetMessage {
        role: BudgetRole::User,
        content: vec![BudgetPart::Text {
            text: marker_text.to_owned(),
        }],
        provider_options: None,
    };

    Some(super::checkpoints::RequestCheckpoint {
        count,
        marker,
        preserve_user,
    })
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
