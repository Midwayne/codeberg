//! Scripted offline `DemoProvider` matching `agent/src/providers/demo/`.

use std::collections::VecDeque;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream;
use tokio_util::sync::CancellationToken;

use crate::demo_script::{plan_turn, DemoTurn};
use crate::demo_stream::{expand_turn, sleep_or_cancel, usage_of};
use crate::error::LlmError;
use crate::provider::{LlmProvider, ModelEventStream};
use crate::types::{ModelEvent, ModelRequest, ModelResponse};

const DEFAULT_DELAY_MS: u64 = 20;
const MAX_DELAY_MS: u64 = 1_000;

/// Offline scripted provider for UI development and tests (no network, no API key).
#[derive(Debug, Clone)]
pub struct DemoProvider {
    delay_ms: u64,
}

struct DemoStreamState {
    queue: VecDeque<(Result<ModelEvent, LlmError>, Duration)>,
    pending_pause: Duration,
    cancel: CancellationToken,
    done: bool,
}

impl Default for DemoProvider {
    fn default() -> Self {
        Self::new(DEFAULT_DELAY_MS)
    }
}

impl DemoProvider {
    /// Creates a `DemoProvider` with delta delay clamped to `0..=1000` milliseconds.
    pub fn new(delay_ms: u64) -> Self {
        Self {
            delay_ms: delay_ms.min(MAX_DELAY_MS),
        }
    }

    /// Reads `CODEBERG_DEMO_DELAY_MS` from the environment, falling back to 20 ms.
    pub fn from_env() -> Self {
        let delay = std::env::var("CODEBERG_DEMO_DELAY_MS")
            .ok()
            .and_then(|raw| raw.trim().parse::<i64>().ok())
            .map(|val| val.clamp(0, MAX_DELAY_MS as i64) as u64)
            .unwrap_or(DEFAULT_DELAY_MS);

        Self::new(delay)
    }

    pub fn delay_ms(&self) -> u64 {
        self.delay_ms
    }
}

#[async_trait]
impl LlmProvider for DemoProvider {
    async fn stream(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }

        let turn = plan_turn(&req);
        let delay = Duration::from_millis(self.delay_ms);
        let state = DemoStreamState {
            queue: expand_turn(turn, delay),
            pending_pause: Duration::ZERO,
            cancel,
            done: false,
        };

        Ok(Box::pin(stream::unfold(state, |mut state| async move {
            if state.done {
                return None;
            }

            if state.cancel.is_cancelled() {
                state.done = true;
                return Some((Err(LlmError::Cancelled), state));
            }

            if !state.pending_pause.is_zero() {
                let wait = std::mem::take(&mut state.pending_pause);

                if !sleep_or_cancel(wait, &state.cancel).await {
                    state.done = true;
                    return Some((Err(LlmError::Cancelled), state));
                }
            }

            let (event, pause_after) = state.queue.pop_front()?;

            if event.is_err() {
                state.done = true;
            } else {
                state.pending_pause = pause_after;
            }

            Some((event, state))
        })))
    }

    async fn generate(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }

        let turn = plan_turn(&req);

        match turn {
            DemoTurn::Error(message) => Err(LlmError::Provider {
                code: None,
                message,
            }),
            DemoTurn::Content {
                blocks,
                finish,
                think_beats,
            } => {
                let wait = Duration::from_millis(self.delay_ms.saturating_mul(think_beats));

                if !wait.is_zero() && !sleep_or_cancel(wait, &cancel).await {
                    return Err(LlmError::Cancelled);
                }

                Ok(ModelResponse {
                    usage: Some(usage_of(&blocks)),
                    content: blocks,
                    finish_reason: finish,
                })
            }
        }
    }
}
