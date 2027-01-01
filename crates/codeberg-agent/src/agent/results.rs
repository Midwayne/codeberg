//! Usage metrics, tool observations, run outcomes, and event sink traits.

use async_trait::async_trait;
use codeberg_llm::{FinishReason, Message, TokenUsage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::agent::evidence::{dedupe_hits, EvidenceHit};
use crate::stream_v1::UiStreamChunk;

/// Per-step model usage emitted after each model call completes.
#[derive(Debug, Clone, PartialEq)]
pub struct StepUsage {
    pub step_number: usize,
    pub model_spec: String,
    pub usage: TokenUsage,
    pub cost_usd: Option<f64>,
    pub finish_reason: FinishReason,
    pub response_time_ms: u64,
}

/// Structured observation emitted for every executed tool invocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolObservation {
    pub step_number: usize,
    pub tool_call_id: String,
    pub tool_name: String,
    pub input: Value,
    pub output: Option<Value>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub duration_ms: u64,
    pub spilled: bool,
}

/// Latency and throughput summary matching `agent/src/core/agent/results.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunPerformance {
    pub output_tokens_per_second: Option<f64>,
    pub response_time_ms: Option<u64>,
}

/// Completed or aborted turn outcome returned by `AgentLoop::run_turn`.
#[derive(Debug, Clone)]
pub struct AgentRunResult {
    pub text: String,
    pub messages: Vec<Message>,
    pub steps: usize,
    pub finish_reason: FinishReason,
    pub cancelled: bool,
    pub step_usages: Vec<StepUsage>,
    pub tool_observations: Vec<ToolObservation>,
    pub sources: Vec<EvidenceHit>,
    pub performance: Option<RunPerformance>,
}

/// Async sink receiving UI stream chunks, step usage, and tool observations.
#[async_trait]
pub trait AgentEventSink: Send + Sync {
    async fn on_chunk(&self, chunk: UiStreamChunk);

    async fn on_step_usage(&self, _usage: StepUsage) {}

    async fn on_tool_observation(&self, _observation: ToolObservation) {}
}

/// Sink forwarding `UiStreamChunk` events into a bounded `tokio::sync::mpsc::Sender`.
pub struct ChannelEventSink {
    chunks: mpsc::Sender<UiStreamChunk>,
    usages: Option<mpsc::Sender<StepUsage>>,
    observations: Option<mpsc::Sender<ToolObservation>>,
}

impl ChannelEventSink {
    /// Creates a sink that forwards only UI stream chunks.
    pub fn new(chunks: mpsc::Sender<UiStreamChunk>) -> Self {
        Self {
            chunks,
            usages: None,
            observations: None,
        }
    }

    /// Attaches a sender receiving structured `StepUsage` records.
    pub fn with_usages(mut self, usages: mpsc::Sender<StepUsage>) -> Self {
        self.usages = Some(usages);
        self
    }

    /// Attaches a sender receiving structured `ToolObservation` records.
    pub fn with_observations(mut self, observations: mpsc::Sender<ToolObservation>) -> Self {
        self.observations = Some(observations);
        self
    }

    /// Returns a clone of the UI stream chunk sender for tool progress reporting.
    pub fn chunk_sender(&self) -> mpsc::Sender<UiStreamChunk> {
        self.chunks.clone()
    }
}

#[async_trait]
impl AgentEventSink for ChannelEventSink {
    async fn on_chunk(&self, chunk: UiStreamChunk) {
        let _ = self.chunks.send(chunk).await;
    }

    async fn on_step_usage(&self, usage: StepUsage) {
        if let Some(tx) = &self.usages {
            let _ = tx.send(usage).await;
        }
    }

    async fn on_tool_observation(&self, observation: ToolObservation) {
        if let Some(tx) = &self.observations {
            let _ = tx.send(observation).await;
        }
    }
}

/// Builds a `RunPerformance` snapshot from raw latency and token counts.
pub fn to_performance(
    response_time_ms: Option<u64>,
    output_tokens_per_second: Option<f64>,
) -> Option<RunPerformance> {
    if response_time_ms.is_none() && output_tokens_per_second.is_none() {
        return None;
    }

    Some(RunPerformance {
        output_tokens_per_second,
        response_time_ms,
    })
}

/// Deduplicates retrieved evidence hits while preserving first-seen order.
pub fn dedupe(results: &[EvidenceHit]) -> Vec<EvidenceHit> {
    dedupe_hits(results)
}
