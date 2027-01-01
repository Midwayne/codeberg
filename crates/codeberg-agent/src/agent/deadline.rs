//! Primed liveness stream wrapper with pre-output retries and idle stall detection.

use std::collections::VecDeque;
use std::time::Duration;

use codeberg_llm::{LlmError, LlmProvider, ModelEvent, ModelEventStream, ModelRequest};
use futures::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::agent::deadline_prime::{sleep_or_cancel, try_prime_once};
use crate::agent::error::AgentLoopError;
use crate::agent::liveness::ModelLiveness;

/// Primed model stream carrying any metadata events buffered before the first output event.
pub struct LiveModelStream {
    buffered: VecDeque<ModelEvent>,
    inner: ModelEventStream,
    attempt_cancel: CancellationToken,
    idle_timeout: Duration,
    idle_ms: u64,
    finished: bool,
}

impl LiveModelStream {
    pub(crate) fn new(
        buffered: VecDeque<ModelEvent>,
        inner: ModelEventStream,
        attempt_cancel: CancellationToken,
        liveness: ModelLiveness,
        finished: bool,
    ) -> Self {
        Self {
            buffered,
            inner,
            attempt_cancel,
            idle_timeout: liveness.idle_timeout(),
            idle_ms: liveness.idle_ms,
            finished,
        }
    }

    /// Reads the next event, failing with `Stalled` if silent past `idle_ms` or `Cancelled`.
    pub async fn next_event(
        &mut self,
        parent_cancel: &CancellationToken,
    ) -> Result<Option<ModelEvent>, AgentLoopError> {
        if parent_cancel.is_cancelled() {
            self.abort();
            return Err(AgentLoopError::Cancelled);
        }

        if let Some(event) = self.buffered.pop_front() {
            return Ok(Some(event));
        }

        if self.finished {
            return Ok(None);
        }

        let item = tokio::select! {
            biased;
            () = parent_cancel.cancelled() => {
                self.abort();
                return Err(AgentLoopError::Cancelled);
            }
            () = tokio::time::sleep(self.idle_timeout) => {
                self.abort();
                return Err(AgentLoopError::Stalled { idle_ms: self.idle_ms });
            }
            next = self.inner.next() => next,
        };

        match item {
            None => {
                if parent_cancel.is_cancelled() {
                    self.abort();
                    return Err(AgentLoopError::Cancelled);
                }

                self.finished = true;
                Ok(None)
            }
            Some(Ok(event)) => Ok(Some(event)),
            Some(Err(LlmError::Cancelled)) => {
                self.finished = true;
                Err(AgentLoopError::Cancelled)
            }
            Some(Err(err)) => {
                self.finished = true;
                Err(AgentLoopError::Llm(err))
            }
        }
    }

    /// Cancels the underlying attempt token and stops polling.
    pub fn abort(&mut self) {
        self.finished = true;
        self.buffered.clear();
        self.attempt_cancel.cancel();
    }
}

/// Opens a provider stream, retrying only pre-output request timeouts.
///
/// Cancellation and non-timeout provider errors are never retried.
pub async fn open_live_stream(
    provider: &dyn LlmProvider,
    req: &ModelRequest,
    liveness: ModelLiveness,
    parent_cancel: &CancellationToken,
) -> Result<LiveModelStream, AgentLoopError> {
    let mut attempt = 0usize;

    loop {
        if parent_cancel.is_cancelled() {
            return Err(AgentLoopError::Cancelled);
        }

        match try_prime_once(provider, req.clone(), liveness, parent_cancel).await {
            Ok(stream) => return Ok(stream),
            Err(AgentLoopError::RequestTimeout { .. })
                if !parent_cancel.is_cancelled() && attempt < liveness.retries =>
            {
                let delay = liveness.backoff_delay(attempt);
                attempt += 1;

                if !sleep_or_cancel(delay, parent_cancel).await {
                    return Err(AgentLoopError::Cancelled);
                }
            }
            Err(err) => return Err(err),
        }
    }
}
