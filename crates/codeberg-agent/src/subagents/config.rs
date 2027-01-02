//! Subagent configuration, environment parsing, and structured error types.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum subagents started by a single `run_subagents` call and default per-chat concurrency.
pub const DEFAULT_MAX_SUBAGENTS: usize = 64;

/// Maximum characters returned inline in a finished subagent report.
pub const DEFAULT_MAX_REPORT_CHARS: usize = 8_000;

/// Default maximum nesting depth (1 = main agent at depth 0 spawns subagents at depth 1).
pub const DEFAULT_MAX_DEPTH: usize = 1;

/// Default minimum interval between live `data-subagent-progress` snapshots.
pub const DEFAULT_PROGRESS_INTERVAL_MS: u64 = 250;

/// Runtime configuration controlling subagent limits and progress cadence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentConfig {
    pub enabled: bool,
    pub max_depth: usize,
    pub max_steps: Option<usize>,
    pub max_subagents: usize,
    pub max_concurrent: usize,
    pub progress_interval_ms: u64,
    pub max_report_chars: usize,
}

impl Default for SubagentConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_depth: DEFAULT_MAX_DEPTH,
            max_steps: None,
            max_subagents: DEFAULT_MAX_SUBAGENTS,
            max_concurrent: DEFAULT_MAX_SUBAGENTS,
            progress_interval_ms: DEFAULT_PROGRESS_INTERVAL_MS,
            max_report_chars: DEFAULT_MAX_REPORT_CHARS,
        }
    }
}

/// Parses `CODEBERG_SUBAGENT_MAX_STEPS`; values below 2 are ignored (matching TS runtime).
pub fn subagent_max_steps_from_env<F>(get_env: F) -> Option<usize>
where
    F: Fn(&str) -> Option<String>,
{
    let raw = get_env("CODEBERG_SUBAGENT_MAX_STEPS")?;
    let trimmed = raw.trim();

    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let steps: usize = trimmed.parse().ok()?;

    (steps >= 2).then_some(steps)
}

/// Structured error returned by subagent setup, dispatch, driver execution, or persistence.
#[derive(Debug, Error)]
pub enum SubagentError {
    #[error("subagents are disabled in this project configuration")]
    Disabled,

    #[error("subagent nesting depth {current} exceeds maximum depth {max_depth}")]
    DepthExceeded { current: usize, max_depth: usize },

    #[error("invalid subagent input: {0}")]
    InvalidInput(String),

    #[error("{0}")]
    UnknownSubagent(String),

    #[error("subagent {0} is still running")]
    Busy(String),

    #[error("subagent execution cancelled")]
    Cancelled,

    #[error("subagent driver error: {0}")]
    Driver(String),

    #[error("subagent transcript error: {0}")]
    Transcript(String),
}

impl SubagentError {
    /// Stable machine-readable error code surfaced to the model and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Disabled => "subagent_disabled",
            Self::DepthExceeded { .. } => "subagent_depth_exceeded",
            Self::InvalidInput(_) => "invalid_subagent_input",
            Self::UnknownSubagent(_) => "unknown_subagent",
            Self::Busy(_) => "subagent_busy",
            Self::Cancelled => "cancelled",
            Self::Driver(_) => "subagent_driver_error",
            Self::Transcript(_) => "subagent_transcript_error",
        }
    }
}
