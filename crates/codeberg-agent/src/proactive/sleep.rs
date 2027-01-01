//! Proactive sleep gating matching `agent/src/core/proactive/sleep.ts`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::proactive::config::ProactiveConfig;
use crate::proactive::usage::ProactiveTracker;

/// Maximum declined sleeps per wait before allowing the agent to sleep anyway.
pub const MAX_NUDGES: usize = 3;

const NUDGES: &[&str] = &[
    "Keep working while it runs.",
    "Use the time: look at the code again, or plan and prepare your next step.",
    "Think through the likely results, success and each plausible failure, and what you will do for each.",
    "Review your findings so far for mistakes, or check what the next step will need.",
];

/// Decision returned when evaluating a `sleep_agent` request proactively.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "kebab-case")]
pub enum ProactiveSleepDecision {
    Sleep,
    KeepWorking {
        running: Vec<String>,
        tokens_left: usize,
        message: String,
    },
    AllFinished {
        message: String,
    },
}

impl ProactiveSleepDecision {
    /// Converts a declined sleep into the tool output payload surfaced to the model.
    pub fn into_tool_output(self) -> Option<Value> {
        match self {
            Self::Sleep => None,
            Self::KeepWorking {
                tokens_left,
                message,
                ..
            } => Some(json!({
                "sleeping": false,
                "proactive": message,
                "proactive_tokens_left": tokens_left,
            })),
            Self::AllFinished { message } => Some(json!({
                "sleeping": false,
                "proactive": message,
            })),
        }
    }
}

/// Evaluates whether a `sleep_agent` request should proceed or nudge continued work.
///
/// `running_job_ids` lists only the jobs from `requested_ids` that are still running
/// or cancelling. Passing `None` falls through to normal sleep when job status cannot
/// be read.
pub fn evaluate_proactive_sleep(
    config: Option<ProactiveConfig>,
    tracker: &ProactiveTracker,
    requested_ids: &[String],
    running_job_ids: Option<&[String]>,
) -> ProactiveSleepDecision {
    let Some(cfg) = config else {
        return ProactiveSleepDecision::Sleep;
    };

    if requested_ids.is_empty() {
        return ProactiveSleepDecision::Sleep;
    }

    let Some(running) = running_job_ids else {
        return ProactiveSleepDecision::Sleep;
    };

    if running.is_empty() {
        return ProactiveSleepDecision::AllFinished {
            message: "Every listed job has already finished. Read the results with background_tool_status instead of sleeping.".to_owned(),
        };
    }

    let (spent, nudges_used) = tracker.begin_wait(requested_ids);
    let left = cfg.max_output_tokens.saturating_sub(spent);

    if left == 0 || nudges_used >= MAX_NUDGES {
        return ProactiveSleepDecision::Sleep;
    }

    let nudge = tracker.record_nudge(requested_ids);
    let hint = NUDGES[(nudge - 1) % NUDGES.len()];
    let message = format!(
        "Not sleeping yet: job {} is still running. {hint} Normal tool permissions apply. Call sleep_agent again when you have nothing useful left to do.",
        running.join(", ")
    );

    ProactiveSleepDecision::KeepWorking {
        running: running.to_vec(),
        tokens_left: left,
        message,
    }
}
