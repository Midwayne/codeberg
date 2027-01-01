//! Decision efficiency and answer distribution statistics tracking.

use std::collections::BTreeMap;
use std::sync::Mutex;

use codeberg_llm::TokenUsage;
use serde::{Deserialize, Serialize};

use super::types::DecisionAnswer;

/// Aggregated statistics across validated decision answers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionDistributionStats {
    pub total_answers: u64,
    pub predicate_count: u64,
    pub choice_count: u64,
    pub score_count: u64,
    pub refusal_count: u64,
    pub choice_counts: BTreeMap<String, u64>,
    pub mean_probability: Option<f64>,
    pub mean_score: Option<f64>,
    pub mean_confidence: Option<f64>,
}

/// Point-in-time efficiency and answer distribution snapshot for a `DecisionRouter`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionEfficiencySnapshot {
    pub total_requests: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub hit_rate: f64,
    pub provider_input_tokens: u64,
    pub provider_output_tokens: u64,
    pub saved_input_tokens: u64,
    pub saved_output_tokens: u64,
    pub distribution: DecisionDistributionStats,
}

#[derive(Debug, Default)]
struct TrackerInner {
    total_requests: u64,
    cache_hits: u64,
    cache_misses: u64,
    provider_input_tokens: u64,
    provider_output_tokens: u64,
    saved_input_tokens: u64,
    saved_output_tokens: u64,
    dist: DecisionDistributionStats,
    prob_sum: f64,
    score_sum: f64,
    conf_sum: f64,
    conf_count: u64,
}

/// Thread-safe tracker recording cache efficiency, token savings, and answer distributions.
#[derive(Debug, Default)]
pub struct DecisionEfficiencyTracker {
    inner: Mutex<TrackerInner>,
}

impl DecisionEfficiencyTracker {
    /// Creates an empty efficiency tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a cache miss followed by a live provider response.
    pub fn record_miss(&self, answers: &[DecisionAnswer], usage: Option<&TokenUsage>) {
        let mut inner = self.inner.lock().expect("efficiency tracker poisoned");
        inner.total_requests += 1;
        inner.cache_misses += 1;

        if let Some(u) = usage {
            inner.provider_input_tokens =
                inner.provider_input_tokens.saturating_add(u.input_tokens);
            inner.provider_output_tokens =
                inner.provider_output_tokens.saturating_add(u.output_tokens);
        }

        record_answers(&mut inner, answers);
    }

    /// Records a cache hit along with the avoided token usage when known.
    pub fn record_hit(&self, answers: &[DecisionAnswer], avoided_usage: Option<&TokenUsage>) {
        let mut inner = self.inner.lock().expect("efficiency tracker poisoned");
        inner.total_requests += 1;
        inner.cache_hits += 1;

        if let Some(u) = avoided_usage {
            inner.saved_input_tokens = inner.saved_input_tokens.saturating_add(u.input_tokens);
            inner.saved_output_tokens = inner.saved_output_tokens.saturating_add(u.output_tokens);
        }

        record_answers(&mut inner, answers);
    }

    /// Returns a cloned snapshot of current efficiency and distribution statistics.
    pub fn snapshot(&self) -> DecisionEfficiencySnapshot {
        let inner = self.inner.lock().expect("efficiency tracker poisoned");
        let hit_rate = if inner.total_requests == 0 {
            0.0
        } else {
            inner.cache_hits as f64 / inner.total_requests as f64
        };

        let mut dist = inner.dist.clone();
        dist.mean_probability = (dist.predicate_count > 0)
            .then_some(inner.prob_sum / dist.predicate_count.max(1) as f64);
        dist.mean_score =
            (dist.score_count > 0).then_some(inner.score_sum / dist.score_count.max(1) as f64);
        dist.mean_confidence =
            (inner.conf_count > 0).then_some(inner.conf_sum / inner.conf_count.max(1) as f64);

        DecisionEfficiencySnapshot {
            total_requests: inner.total_requests,
            cache_hits: inner.cache_hits,
            cache_misses: inner.cache_misses,
            hit_rate,
            provider_input_tokens: inner.provider_input_tokens,
            provider_output_tokens: inner.provider_output_tokens,
            saved_input_tokens: inner.saved_input_tokens,
            saved_output_tokens: inner.saved_output_tokens,
            distribution: dist,
        }
    }
}

fn record_answers(inner: &mut TrackerInner, answers: &[DecisionAnswer]) {
    for answer in answers {
        inner.dist.total_answers += 1;

        match answer {
            DecisionAnswer::Predicate {
                probability,
                confidence,
                ..
            } => {
                inner.dist.predicate_count += 1;
                inner.prob_sum += *probability;
                add_conf(inner, *confidence);
            }
            DecisionAnswer::Choice {
                choice, confidence, ..
            } => {
                inner.dist.choice_count += 1;
                *inner.dist.choice_counts.entry(choice.clone()).or_insert(0) += 1;
                add_conf(inner, *confidence);
            }
            DecisionAnswer::Score {
                score, confidence, ..
            } => {
                inner.dist.score_count += 1;
                inner.score_sum += *score;
                add_conf(inner, *confidence);
            }
            DecisionAnswer::Refusal { .. } => {
                inner.dist.refusal_count += 1;
            }
        }
    }
}

fn add_conf(inner: &mut TrackerInner, confidence: Option<f64>) {
    if let Some(c) = confidence {
        inner.conf_sum += c;
        inner.conf_count += 1;
    }
}
