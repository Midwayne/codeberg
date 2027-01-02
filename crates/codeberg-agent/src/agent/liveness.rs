//! Model liveness timeouts matching `agent/src/core/agent/liveness.ts`.

use std::time::Duration;

use codeberg_llm::ModelEvent;

/// Default wait for the provider to emit its first output event (10 minutes).
pub const DEFAULT_REQUEST_TIMEOUT_MS: u64 = 600_000;

/// Default allowed silence between consecutive streamed events (5 minutes).
pub const DEFAULT_IDLE_TIMEOUT_MS: u64 = 300_000;

/// Default retry attempts for requests that time out before producing output.
pub const DEFAULT_TIMEOUT_RETRIES: usize = 3;

/// Default base exponential backoff delay between pre-output timeout retries.
pub const DEFAULT_RETRY_BASE_MS: u64 = 1_000;

/// Maximum backoff delay between pre-output timeout retries.
pub const MAX_RETRY_BACKOFF_MS: u64 = 30_000;

/// Liveness parameters bounding silence rather than total turn duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelLiveness {
    pub request_ms: u64,
    pub idle_ms: u64,
    pub retries: usize,
    pub retry_base_ms: u64,
}

impl Default for ModelLiveness {
    fn default() -> Self {
        Self {
            request_ms: DEFAULT_REQUEST_TIMEOUT_MS,
            idle_ms: DEFAULT_IDLE_TIMEOUT_MS,
            retries: DEFAULT_TIMEOUT_RETRIES,
            retry_base_ms: DEFAULT_RETRY_BASE_MS,
        }
    }
}

impl ModelLiveness {
    /// Returns the initial response wait as a `Duration`.
    pub fn request_timeout(self) -> Duration {
        Duration::from_millis(self.request_ms)
    }

    /// Returns the inter-event idle limit as a `Duration`.
    pub fn idle_timeout(self) -> Duration {
        Duration::from_millis(self.idle_ms)
    }

    /// Returns the capped exponential backoff delay for 0-based retry index `attempt`.
    pub fn backoff_delay(self, attempt: usize) -> Duration {
        let shift = attempt.min(16) as u32;
        let scaled = self.retry_base_ms.saturating_mul(1u64 << shift);

        Duration::from_millis(scaled.min(MAX_RETRY_BACKOFF_MS))
    }
}

/// Reads liveness settings from `CODEBERG_MODEL_*` environment variables.
pub fn model_liveness_from_env<F>(env: F) -> ModelLiveness
where
    F: Fn(&str) -> Option<String>,
{
    ModelLiveness {
        request_ms: parse_count(
            env("CODEBERG_MODEL_REQUEST_TIMEOUT_MS").as_deref(),
            DEFAULT_REQUEST_TIMEOUT_MS,
            1,
        ),
        idle_ms: parse_count(
            env("CODEBERG_MODEL_IDLE_TIMEOUT_MS").as_deref(),
            DEFAULT_IDLE_TIMEOUT_MS,
            1,
        ),
        retries: parse_count(
            env("CODEBERG_MODEL_TIMEOUT_RETRIES").as_deref(),
            DEFAULT_TIMEOUT_RETRIES as u64,
            0,
        ) as usize,
        retry_base_ms: DEFAULT_RETRY_BASE_MS,
    }
}

/// Returns `true` when `event` proves the provider is actively producing output.
pub fn is_output_event(event: &ModelEvent) -> bool {
    match event {
        ModelEvent::ReasoningStart { .. }
        | ModelEvent::ReasoningDelta { .. }
        | ModelEvent::ReasoningEnd { .. }
        | ModelEvent::RedactedReasoning { .. }
        | ModelEvent::TextStart { .. }
        | ModelEvent::TextDelta { .. }
        | ModelEvent::TextEnd { .. }
        | ModelEvent::ToolCallStart { .. }
        | ModelEvent::ToolCallDelta { .. }
        | ModelEvent::ToolCallEnd { .. }
        | ModelEvent::Source { .. }
        | ModelEvent::Finish { .. } => true,
        ModelEvent::Usage(_) => false,
    }
}

fn parse_count(raw: Option<&str>, fallback: u64, minimum: u64) -> u64 {
    let Some(trimmed) = raw.map(str::trim) else {
        return fallback;
    };

    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return fallback;
    }

    let Ok(parsed) = trimmed.parse::<u64>() else {
        return fallback;
    };

    if parsed >= minimum {
        parsed
    } else {
        fallback
    }
}
