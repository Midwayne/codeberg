//! `LlmProvider` decorator recording in-flight step output tokens for proactive waits.

use std::sync::Arc;

use async_trait::async_trait;
use codeberg_llm::{LlmError, LlmProvider, ModelEventStream, ModelRequest, ModelResponse};
use futures::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::proactive::usage::ProactiveTracker;

/// Wraps an `LlmProvider` to keep `ProactiveTracker` current while a step streams.
pub struct StepUsageTrackingProvider {
    inner: Arc<dyn LlmProvider>,
    tracker: ProactiveTracker,
}

impl StepUsageTrackingProvider {
    /// Decorates `inner` so every streamed delta and usage report updates `tracker`.
    pub fn new(inner: Arc<dyn LlmProvider>, tracker: ProactiveTracker) -> Self {
        Self { inner, tracker }
    }

    /// Returns a clone of the underlying tracker.
    pub fn tracker(&self) -> ProactiveTracker {
        self.tracker.clone()
    }
}

#[async_trait]
impl LlmProvider for StepUsageTrackingProvider {
    async fn stream(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        let upstream = self.inner.stream(req, cancel).await?;
        let tracker = self.tracker.clone();
        let mut streamed_chars = 0usize;

        let mapped = upstream.map(move |item| {
            if let Ok(event) = &item {
                tracker.record_stream_event(event, &mut streamed_chars);
            }

            item
        });

        Ok(Box::pin(mapped))
    }

    async fn generate(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        let response = self.inner.generate(req, cancel).await?;

        if let Some(usage) = &response.usage {
            self.tracker.note_step_output(usage.output_tokens as usize);
        }

        Ok(response)
    }
}
