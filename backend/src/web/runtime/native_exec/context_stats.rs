//! Per-chat context meter stats persistence under `<sessions_dir>/.context/<chat_id>.json`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use codeberg_agent::agent::ContextReportHook;
use codeberg_agent::budget::ContextRequestReport;
use codeberg_d::local_views::DEFAULT_JSON_LIMIT;
use codeberg_d::platform::{ensure_dir_nofollow, read_bounded_nofollow, write_atomic};
use codeberg_d::session_store::is_valid_session_id;
use serde::{Deserialize, Serialize};

const MAX_RECENT_POINTS: usize = 60;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ContextPoint {
    pub at: i64,
    pub estimated: usize,
    pub summarized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatContextStats {
    pub version: u8,
    pub requests: usize,
    pub compactions: usize,
    pub clearing_passes: usize,
    pub peak: usize,
    pub input_tokens: usize,
    pub cache_read_tokens: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<ContextRequestReport>,
    pub recent: Vec<ContextPoint>,
}

impl Default for ChatContextStats {
    fn default() -> Self {
        Self {
            version: 1,
            requests: 0,
            compactions: 0,
            clearing_passes: 0,
            peak: 0,
            input_tokens: 0,
            cache_read_tokens: 0,
            last: None,
            recent: Vec::new(),
        }
    }
}

/// Returns an `AgentLoopConfig::on_context_report` hook that atomically persists `ChatContextStats`.
pub(crate) fn context_report_hook(sessions_dir: PathBuf, chat_id: String) -> ContextReportHook {
    let lock = Arc::new(Mutex::new(()));

    Arc::new(move |report: ContextRequestReport| {
        if !is_valid_session_id(&chat_id) {
            return;
        }

        let dir = sessions_dir.clone();
        let id = chat_id.clone();
        let guard_lock = Arc::clone(&lock);

        tokio::task::spawn_blocking(move || {
            let _guard = guard_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let _ = persist_context_report(&dir, &id, report);
        });
    })
}

pub(crate) fn fold_context_report(
    mut stats: ChatContextStats,
    report: ContextRequestReport,
) -> ChatContextStats {
    let prev_cleared = stats.last.as_ref().map_or(0, |prev| prev.counts.cleared);
    let prev_summarized = stats.last.as_ref().is_some_and(|prev| prev.summarized);

    if report.counts.cleared > prev_cleared {
        stats.clearing_passes = stats.clearing_passes.saturating_add(1);
    }

    if report.summarized && !prev_summarized {
        stats.compactions = stats.compactions.saturating_add(1);
    }

    stats.requests = stats.requests.saturating_add(1);
    stats.peak = stats.peak.max(report.estimated);

    if let Some(usage) = &report.usage {
        stats.input_tokens = stats.input_tokens.saturating_add(usage.input.unwrap_or(0));
        stats.cache_read_tokens = stats
            .cache_read_tokens
            .saturating_add(usage.cache_read.unwrap_or(0));
    }

    stats.recent.push(ContextPoint {
        at: report.at,
        estimated: report.estimated,
        summarized: report.summarized,
    });

    if stats.recent.len() > MAX_RECENT_POINTS {
        let excess = stats.recent.len() - MAX_RECENT_POINTS;
        stats.recent.drain(..excess);
    }

    stats.last = Some(report);
    stats
}

fn persist_context_report(
    sessions_dir: &Path,
    chat_id: &str,
    report: ContextRequestReport,
) -> std::io::Result<()> {
    let context_dir = sessions_dir.join(".context");
    let filename = format!("{chat_id}.json");
    let path = context_dir.join(&filename);

    let existing = read_bounded_nofollow(&path, DEFAULT_JSON_LIMIT)
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<ChatContextStats>(&bytes).ok())
        .filter(|stats| stats.version == 1)
        .unwrap_or_default();

    let updated = fold_context_report(existing, report);
    let bytes = serde_json::to_vec(&updated).map_err(std::io::Error::other)?;
    let dir = ensure_dir_nofollow(&context_dir)?;
    write_atomic(&dir, &context_dir, &filename, &bytes)?;

    Ok(())
}
