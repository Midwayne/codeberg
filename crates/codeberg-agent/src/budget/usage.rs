//! Bounded per-model usage calibrator matching `agent/src/core/request-budget/usage.ts`.

use super::estimate::{estimate_request, prompt_fingerprints, schema_key};
use super::types::{BudgetRequest, ModelUsage};

const MAX_ANCHORS: usize = 64;
const UNMEASURED_MULTIPLIER: f64 = 1.15;

struct UsageAnchor {
    tools: String,
    messages: Vec<String>,
    estimated: usize,
    measured: usize,
}

/// Calibrates request token estimates against measured provider input usage for exact prefixes.
#[derive(Default)]
pub struct RequestUsage {
    anchors: Vec<UsageAnchor>,
}

impl RequestUsage {
    /// Return a calibrated token estimate, falling back to `estimate_request`.
    pub fn estimate(&self, request: &BudgetRequest) -> usize {
        let estimated = estimate_request(request);

        if self.anchors.is_empty() {
            return estimated;
        }

        let tools = schema_key(request);
        let messages = prompt_fingerprints(&request.prompt);

        for anchor in self.anchors.iter().rev() {
            if anchor.tools != tools || anchor.messages.len() > messages.len() {
                continue;
            }

            if anchor
                .messages
                .iter()
                .zip(messages.iter())
                .any(|(left, right)| left != right)
            {
                continue;
            }

            let unmeasured = estimated.saturating_sub(anchor.estimated);
            let adjusted =
                anchor.measured + (unmeasured as f64 * UNMEASURED_MULTIPLIER).ceil() as usize;

            return estimated.max(adjusted);
        }

        estimated
    }

    /// Record a completed request's provider-reported total input tokens.
    pub fn record(&mut self, request: &BudgetRequest, usage: &ModelUsage) {
        let Some(measured) = usage.input_total.filter(|n| *n > 0) else {
            return;
        };

        self.anchors.push(UsageAnchor {
            tools: schema_key(request),
            messages: prompt_fingerprints(&request.prompt),
            estimated: estimate_request(request),
            measured,
        });

        if self.anchors.len() > MAX_ANCHORS {
            self.anchors.remove(0);
        }
    }
}
