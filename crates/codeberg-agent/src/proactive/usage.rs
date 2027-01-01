//! Turn- and step-level output token accounting for proactive background waits.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use codeberg_llm::ModelEvent;

/// Approximate characters per output token while a step is still streaming.
pub const CHARS_PER_TOKEN: usize = 4;

/// State tracked for one set of waited-on background job IDs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProactiveWait {
    pub start_tokens: usize,
    pub nudges: usize,
    pub opening: bool,
}

/// Inner counters tracking output tokens across steps in a turn.
#[derive(Debug, Default)]
struct ProactiveState {
    output_tokens: usize,
    loop_tokens: usize,
    step_tokens: usize,
    waits: BTreeMap<String, ProactiveWait>,
}

/// Thread-safe proactive output-token tracker replacing Node's `AsyncLocalStorage`.
#[derive(Clone, Default)]
pub struct ProactiveTracker {
    state: Arc<Mutex<ProactiveState>>,
}

impl ProactiveTracker {
    /// Creates an empty tracker at zero tokens.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds output tokens completed since the previous step and settles opening waits.
    ///
    /// A smaller `loop_total` indicates a restarted loop, so its entire sum is treated as new.
    pub fn note_turn_usage(&self, step_outputs: &[usize]) {
        let mut guard = self.state.lock().expect("proactive tracker lock poisoned");
        let loop_total: usize = step_outputs.iter().copied().sum();
        let added = if loop_total >= guard.loop_tokens {
            loop_total - guard.loop_tokens
        } else {
            loop_total
        };

        guard.output_tokens += added;
        guard.loop_tokens = loop_total;
        guard.step_tokens = 0;

        let settled = guard.output_tokens;

        for wait in guard.waits.values_mut() {
            if wait.opening {
                wait.start_tokens = settled;
                wait.opening = false;
            }
        }
    }

    /// Updates the in-flight step's output token count (estimate or reported usage).
    pub fn note_step_output(&self, tokens: usize) {
        let mut guard = self.state.lock().expect("proactive tracker lock poisoned");
        guard.step_tokens = tokens;
    }

    /// Returns total output tokens generated this turn, including the in-flight step.
    pub fn turn_output_tokens(&self) -> usize {
        let guard = self.state.lock().expect("proactive tracker lock poisoned");
        guard.output_tokens + guard.step_tokens
    }

    /// Updates in-flight output tokens from a streamed `ModelEvent`.
    pub fn record_stream_event(&self, event: &ModelEvent, streamed_chars: &mut usize) {
        let added = match event {
            ModelEvent::TextDelta { delta, .. }
            | ModelEvent::ReasoningDelta { delta, .. }
            | ModelEvent::ToolCallDelta { delta, .. } => delta.encode_utf16().count(),
            ModelEvent::Usage(usage) => {
                self.note_step_output(usage.output_tokens as usize);
                return;
            }
            ModelEvent::ReasoningStart { .. }
            | ModelEvent::ReasoningEnd { .. }
            | ModelEvent::RedactedReasoning { .. }
            | ModelEvent::TextStart { .. }
            | ModelEvent::TextEnd { .. }
            | ModelEvent::ToolCallStart { .. }
            | ModelEvent::ToolCallEnd { .. }
            | ModelEvent::Source { .. }
            | ModelEvent::Finish { .. } => 0,
        };

        if added > 0 {
            *streamed_chars += added;
            let estimate = (*streamed_chars).div_ceil(CHARS_PER_TOKEN);
            self.note_step_output(estimate);
        }
    }

    /// Opens or updates a proactive wait record and returns `(tokens_spent, nudges_used)`.
    pub fn begin_wait(&self, job_ids: &[String]) -> (usize, usize) {
        let key = wait_key(job_ids);
        let mut guard = self.state.lock().expect("proactive tracker lock poisoned");
        let output_tokens = guard.output_tokens;
        let step_tokens = guard.step_tokens;
        let wait = guard.waits.entry(key).or_insert_with(|| ProactiveWait {
            start_tokens: output_tokens,
            nudges: 0,
            opening: true,
        });

        let spent = if wait.opening {
            0
        } else {
            (output_tokens + step_tokens).saturating_sub(wait.start_tokens)
        };

        (spent, wait.nudges)
    }

    /// Increments the nudge count for `job_ids` and returns the new 1-based nudge number.
    pub fn record_nudge(&self, job_ids: &[String]) -> usize {
        let key = wait_key(job_ids);
        let mut guard = self.state.lock().expect("proactive tracker lock poisoned");
        let output_tokens = guard.output_tokens;
        let wait = guard.waits.entry(key).or_insert_with(|| ProactiveWait {
            start_tokens: output_tokens,
            nudges: 0,
            opening: true,
        });

        wait.nudges += 1;
        wait.nudges
    }

    /// Atomically checks budget/nudge limits for `job_ids` and increments nudges when permitted.
    ///
    /// Returns `Some((nudge_number, tokens_left))` when a nudge was granted, or `None` once
    /// either `max_output_tokens` or `max_nudges` has been exhausted.
    pub fn try_nudge(
        &self,
        job_ids: &[String],
        max_output_tokens: usize,
        max_nudges: usize,
    ) -> Option<(usize, usize)> {
        let key = wait_key(job_ids);
        let mut guard = self.state.lock().expect("proactive tracker lock poisoned");
        let output_tokens = guard.output_tokens;
        let step_tokens = guard.step_tokens;
        let wait = guard.waits.entry(key).or_insert_with(|| ProactiveWait {
            start_tokens: output_tokens,
            nudges: 0,
            opening: true,
        });

        let spent = if wait.opening {
            0
        } else {
            (output_tokens + step_tokens).saturating_sub(wait.start_tokens)
        };
        let left = max_output_tokens.saturating_sub(spent);

        if left == 0 || wait.nudges >= max_nudges {
            return None;
        }

        wait.nudges += 1;

        Some((wait.nudges, left))
    }
}

fn wait_key(job_ids: &[String]) -> String {
    let mut sorted = job_ids.to_vec();
    sorted.sort();
    sorted.join("\n")
}
