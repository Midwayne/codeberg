//! Single-attempt stream priming until the first output event or request timeout.

use std::collections::VecDeque;
use std::time::Duration;

use codeberg_llm::{LlmError, LlmProvider, ModelRequest};
use futures::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::agent::deadline::LiveModelStream;
use crate::agent::error::AgentLoopError;
use crate::agent::liveness::{is_output_event, ModelLiveness};

/// Opens one provider stream and buffers metadata events until the first output arrives.
pub(crate) async fn try_prime_once(
    provider: &dyn LlmProvider,
    req: ModelRequest,
    liveness: ModelLiveness,
    parent_cancel: &CancellationToken,
) -> Result<LiveModelStream, AgentLoopError> {
    let attempt_cancel = parent_cancel.child_token();
    let deadline = tokio::time::Instant::now() + liveness.request_timeout();

    let stream_res = tokio::select! {
        biased;
        () = parent_cancel.cancelled() => {
            attempt_cancel.cancel();
            return Err(AgentLoopError::Cancelled);
        }
        () = tokio::time::sleep_until(deadline) => {
            attempt_cancel.cancel();
            return Err(AgentLoopError::RequestTimeout { request_ms: liveness.request_ms });
        }
        res = provider.stream(req, attempt_cancel.clone()) => res,
    };

    let mut inner = match stream_res {
        Ok(stream) => stream,
        Err(LlmError::Cancelled) => {
            attempt_cancel.cancel();
            return Err(AgentLoopError::Cancelled);
        }
        Err(err) => {
            attempt_cancel.cancel();
            return Err(AgentLoopError::Llm(err));
        }
    };

    let mut buffered = VecDeque::new();

    loop {
        let next = tokio::select! {
            biased;
            () = parent_cancel.cancelled() => {
                attempt_cancel.cancel();
                return Err(AgentLoopError::Cancelled);
            }
            () = tokio::time::sleep_until(deadline) => {
                attempt_cancel.cancel();
                return Err(AgentLoopError::RequestTimeout { request_ms: liveness.request_ms });
            }
            item = inner.next() => item,
        };

        match next {
            None => {
                if parent_cancel.is_cancelled() {
                    attempt_cancel.cancel();
                    return Err(AgentLoopError::Cancelled);
                }

                if buffered.is_empty() {
                    return Err(AgentLoopError::EmptyStream);
                }

                return Ok(LiveModelStream::new(
                    buffered,
                    inner,
                    attempt_cancel,
                    liveness,
                    true,
                ));
            }
            Some(Ok(event)) => {
                let output = is_output_event(&event);
                buffered.push_back(event);

                if output {
                    return Ok(LiveModelStream::new(
                        buffered,
                        inner,
                        attempt_cancel,
                        liveness,
                        false,
                    ));
                }
            }
            Some(Err(LlmError::Cancelled)) => {
                attempt_cancel.cancel();
                return Err(AgentLoopError::Cancelled);
            }
            Some(Err(err)) => {
                attempt_cancel.cancel();
                return Err(AgentLoopError::Llm(err));
            }
        }
    }
}

/// Sleeps for `duration` or returns `false` immediately when `cancel` fires.
pub(crate) async fn sleep_or_cancel(duration: Duration, cancel: &CancellationToken) -> bool {
    if duration.is_zero() {
        return !cancel.is_cancelled();
    }

    tokio::select! {
        biased;
        () = cancel.cancelled() => false,
        () = tokio::time::sleep(duration) => true,
    }
}
