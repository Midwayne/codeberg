//! Decision usage attribution records and sinks.

use std::sync::Mutex;

use async_trait::async_trait;
use codeberg_llm::TokenUsage;
use serde::{Deserialize, Serialize};

/// Attributed usage record emitted after each live decision model invocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionUsageRecord {
    pub model_key: String,
    pub provider: String,
    pub model: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,

    pub usage: TokenUsage,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,

    pub latency_ms: u64,
}

/// Sink receiving attributed decision usage records (errors are logged/ignored by callers).
#[async_trait]
pub trait DecisionUsageSink: Send + Sync {
    /// Persists or publishes one attributed usage record.
    async fn record(&self, record: DecisionUsageRecord) -> Result<(), String>;
}

/// In-memory `DecisionUsageSink` suitable for diagnostics, aggregation, and tests.
#[derive(Debug, Default)]
pub struct MemoryUsageSink {
    records: Mutex<Vec<DecisionUsageRecord>>,
}

impl MemoryUsageSink {
    /// Creates an empty in-memory sink.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a cloned snapshot of all recorded usage entries.
    pub fn records(&self) -> Vec<DecisionUsageRecord> {
        self.records
            .lock()
            .expect("memory usage sink mutex poisoned")
            .clone()
    }
}

#[async_trait]
impl DecisionUsageSink for MemoryUsageSink {
    async fn record(&self, record: DecisionUsageRecord) -> Result<(), String> {
        self.records
            .lock()
            .expect("memory usage sink mutex poisoned")
            .push(record);
        Ok(())
    }
}
