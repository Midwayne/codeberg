//! Per-tool timeout wrapping and cancellation propagation for codebase tools.

use std::future::Future;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::tools::core::ToolOutcome;

/// Default foreground tool timeout (10 minutes), matching `agent/src/core/tools/timeout.ts`.
pub const DEFAULT_TOOL_TIMEOUT: Duration = Duration::from_secs(600);

/// Parses `CODEBERG_TOOL_TIMEOUT_MS` into an optional timeout (`0` disables the limit).
pub fn tool_timeout_from_env() -> Option<Duration> {
    let raw = std::env::var("CODEBERG_TOOL_TIMEOUT_MS").ok()?;

    parse_timeout_ms(&raw)
}

/// Parses a millisecond string (`0` disables timeouts; invalid strings fall back to default).
pub fn parse_timeout_ms(raw: &str) -> Option<Duration> {
    let trimmed = raw.trim();

    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some(DEFAULT_TOOL_TIMEOUT);
    }

    let Ok(ms) = trimmed.parse::<u64>() else {
        return Some(DEFAULT_TOOL_TIMEOUT);
    };

    if ms == 0 {
        return None;
    }

    Some(Duration::from_millis(ms))
}

/// Runs `work` with a child cancellation token and optional deadline.
pub async fn run_with_timeout<F, Fut>(
    name: &str,
    timeout: Option<Duration>,
    parent: &CancellationToken,
    work: F,
) -> ToolOutcome
where
    F: FnOnce(CancellationToken) -> Fut,
    Fut: Future<Output = ToolOutcome>,
{
    if parent.is_cancelled() {
        return cancelled_outcome(name);
    }

    let child = parent.child_token();
    let fut = work(child.clone());

    let Some(limit) = timeout else {
        return tokio::select! {
            biased;
            _ = parent.cancelled() => {
                child.cancel();
                cancelled_outcome(name)
            }
            outcome = fut => outcome,
        };
    };

    tokio::select! {
        biased;
        _ = parent.cancelled() => {
            child.cancel();
            cancelled_outcome(name)
        }
        outcome = fut => outcome,
        _ = tokio::time::sleep(limit) => {
            child.cancel();
            timeout_outcome(name, limit)
        }
    }
}

/// Builds a standardized cancelled error outcome.
pub fn cancelled_outcome(name: &str) -> ToolOutcome {
    ToolOutcome::error("cancelled", format!("{name} was cancelled."))
}

fn timeout_outcome(name: &str, duration: Duration) -> ToolOutcome {
    let label = format_duration(duration);

    ToolOutcome::error(
        "timeout",
        format!(
            "{name} did not finish within {label} and was stopped. \
             Its outcome is uncertain; check before calling it again."
        ),
    )
}

fn format_duration(duration: Duration) -> String {
    let ms = duration.as_millis();

    if ms < 1_000 {
        return format!("{ms} ms");
    }

    if ms.is_multiple_of(60_000) {
        let minutes = ms / 60_000;
        let suffix = if minutes == 1 { "" } else { "s" };

        return format!("{minutes} minute{suffix}");
    }

    let seconds = (ms as f64 / 1_000.0).round() as u64;

    format!("{seconds} seconds")
}
