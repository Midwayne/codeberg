//! Retry policy constants, failure classification, and `CODEBERG_LEARNING_USE` parsing.

use crate::settings::{DatasetKindsSettings, KnowledgeCategoriesSettings, LearningSettings};

use super::queue_types::{FailureCategory, JobKind, LearningJob};

pub const DEFAULT_LEASE_MS: u64 = 10 * 60_000;
pub const BACKOFF_MS: [u64; 5] = [
    60_000,
    5 * 60_000,
    15 * 60_000,
    60 * 60_000,
    4 * 60 * 60_000,
];
pub const MAX_ATTEMPTS: u32 = 5;
pub const OUTAGE_COOLDOWN_MS: u64 = 60 * 60_000;
pub const MAX_RETRY_CYCLES: u32 = 5;

/// Returns true when `settings` allow executing `job`.
pub fn is_job_enabled_by_settings(job: &LearningJob, settings: &LearningSettings) -> bool {
    if !settings.enabled {
        return false;
    }

    match job.kind {
        JobKind::EvaluateOutput => settings.datasets && settings.evals,
        JobKind::ExtractProfile => settings.profile,
        JobKind::SyncPortable => settings.portable,
        JobKind::RewritePortable => settings.portable && settings.knowledge,
        JobKind::ExtractDataset => settings.datasets && any_dataset_kind_enabled(&settings.kinds),
        JobKind::ConsolidateKnowledge => {
            let daily = job.interaction_id.starts_with("dream-daily-");
            settings.knowledge
                && any_knowledge_category_enabled(&settings.categories)
                && (!daily || settings.dreaming)
        }
        JobKind::ExtractKnowledge => {
            let capture_allowed = if job.source_refresh {
                settings.knowledge_refresh
            } else {
                settings.knowledge_capture
            };

            settings.knowledge
                && any_knowledge_category_enabled(&settings.categories)
                && capture_allowed
        }
    }
}

fn any_knowledge_category_enabled(cats: &KnowledgeCategoriesSettings) -> bool {
    cats.services || cats.flows || cats.concepts || cats.debugging || cats.procedures
}

fn any_dataset_kind_enabled(kinds: &DatasetKindsSettings) -> bool {
    kinds.retrieval
        || kinds.sft
        || kinds.preferences
        || kinds.rlvr
        || kinds.hard_negatives
        || kinds.hard_negative_candidates
}

/// Returns true for external outage categories eligible for cool-down retries.
pub fn is_outage(category: Option<FailureCategory>) -> bool {
    matches!(
        category,
        Some(
            FailureCategory::NetworkError
                | FailureCategory::RateLimited
                | FailureCategory::ProviderUnavailable
        )
    )
}

/// Returns true unless the failure is permanently non-retryable.
pub fn is_transient_failure(category: FailureCategory) -> bool {
    !matches!(category, FailureCategory::PermanentError)
}

/// Classifies an error string and optional HTTP status code into a `FailureCategory`.
pub fn classify_failure(error: &str, status_code: Option<u16>) -> FailureCategory {
    if status_code == Some(429) {
        return FailureCategory::RateLimited;
    }

    if let Some(code) = status_code {
        if code >= 500 || code == 401 || code == 403 {
            return FailureCategory::ProviderUnavailable;
        }
    }

    let text = error.to_ascii_lowercase();

    if text.contains("permanent_error") {
        return FailureCategory::PermanentError;
    }

    if text.contains("rate limit") || text.contains("rate_limit") || text.contains("429") {
        return FailureCategory::RateLimited;
    }

    if [
        "overloaded",
        "service unavailable",
        "bad gateway",
        "gateway timeout",
    ]
    .iter()
    .any(|needle| text.contains(needle))
    {
        return FailureCategory::ProviderUnavailable;
    }

    if [
        "network",
        "fetch failed",
        "econn",
        "enotfound",
        "timeout",
        "offline",
    ]
    .iter()
    .any(|needle| text.contains(needle))
    {
        return FailureCategory::NetworkError;
    }

    if text.contains("repository") || text.contains("enoent") {
        return FailureCategory::RepositoryUnavailable;
    }

    if text.contains("invalid_response")
        || text.contains("invalid response")
        || text.contains("invalid json")
        || text.contains("schema")
    {
        return FailureCategory::InvalidResponse;
    }

    FailureCategory::ModelError
}

/// Interprets `CODEBERG_LEARNING_USE` identically to `agent/src/core/config.ts`.
pub fn learning_enabled_from_env() -> bool {
    let raw = std::env::var("CODEBERG_LEARNING_USE").unwrap_or_default();
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "false" | "0" | "off" | "no"
    )
}
