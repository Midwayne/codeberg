//! Model memory profiles and window limits matching `agent/src/providers/profiles.ts`.

use serde::{Deserialize, Serialize};

/// Conservative default cap on tokens sent in one request even on 1M-context models.
pub const DEFAULT_WORKING_WINDOW: usize = 200_000;

/// Default output token reservation when `max_output_tokens` is unset.
pub const DEFAULT_MAX_OUTPUT_TOKENS: usize = 8_192;

/// Legacy transcript fraction retained for parity with `agent/src/providers/profiles.ts`.
pub const HISTORY_BUDGET_FRACTION: f64 = 0.5;

/// Legacy prune fraction retained for parity with `agent/src/providers/profiles.ts`.
pub const PRUNE_BUDGET_FRACTION: f64 = 0.6;

/// Prompt-caching strategy selected per provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheStrategy {
    Anthropic,
    Openai,
    None,
}

/// Memory limits and caching metadata resolved from a `provider:model` spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProfile {
    pub provider: String,
    pub model_id: String,
    pub context_window: usize,
    pub working_window: Option<usize>,
    pub cache: CacheStrategy,
}

impl Default for ModelProfile {
    fn default() -> Self {
        Self {
            provider: String::new(),
            model_id: String::new(),
            context_window: 1_000_000,
            working_window: None,
            cache: CacheStrategy::None,
        }
    }
}

/// Resolve a `ModelProfile` from a `provider:model` spec matching `profiles.ts`.
pub fn profile_for(spec: &str) -> ModelProfile {
    let (provider, model_id) = spec.split_once(':').map_or(("", spec), |(p, m)| (p, m));
    let id = model_id.to_lowercase();

    let context_window = match provider {
        "anthropic" => {
            if id.contains("haiku") {
                200_000
            } else {
                1_000_000
            }
        }
        "google" => 1_000_000,
        "openai" => {
            if id.contains("gpt-4.1") || id.contains("gpt-5") || is_o_series(&id) {
                1_000_000
            } else {
                128_000
            }
        }
        _ => 32_000,
    };

    let cache = match provider {
        "anthropic" => CacheStrategy::Anthropic,
        "openai" => CacheStrategy::Openai,
        _ => CacheStrategy::None,
    };

    ModelProfile {
        provider: provider.to_owned(),
        model_id: model_id.to_owned(),
        context_window,
        working_window: Some(DEFAULT_WORKING_WINDOW),
        cache,
    }
}

/// Resolve a `ModelProfile` applying `CODEBERG_CONTEXT_WINDOW` and `CODEBERG_CONTEXT_BUDGET`.
pub fn profile_for_env<F>(spec: &str, env: F) -> ModelProfile
where
    F: Fn(&str) -> Option<String>,
{
    let mut profile = profile_for(spec);

    if let Some(window) = positive_tokens(env("CODEBERG_CONTEXT_WINDOW").as_deref()) {
        profile.context_window = window;
    }

    if let Some(budget) = positive_tokens(env("CODEBERG_CONTEXT_BUDGET").as_deref()) {
        profile.working_window = Some(budget);
    }

    profile
}

fn positive_tokens(raw: Option<&str>) -> Option<usize> {
    let trimmed = raw?.trim();

    if trimmed.is_empty() {
        return None;
    }

    let parsed: f64 = trimmed.parse().ok()?;

    if !parsed.is_finite() || parsed <= 0.0 {
        return None;
    }

    let floored = parsed.floor();

    if floored < 1.0 || floored > (usize::MAX as f64) {
        return None;
    }

    Some(floored as usize)
}

/// Working token window capped by `working_window`.
pub fn budget_window(profile: &ModelProfile) -> usize {
    profile
        .working_window
        .map_or(profile.context_window, |cap| {
            profile.context_window.min(cap)
        })
}

/// Transcript-only history compaction budget.
pub fn history_budget(profile: &ModelProfile) -> usize {
    (budget_window(profile) as f64 * HISTORY_BUDGET_FRACTION).floor() as usize
}

/// Legacy transcript-only prune threshold.
pub fn prune_budget(profile: &ModelProfile) -> usize {
    (budget_window(profile) as f64 * PRUNE_BUDGET_FRACTION).floor() as usize
}

fn is_o_series(id: &str) -> bool {
    let bytes = id.as_bytes();

    for i in 0..bytes.len().saturating_sub(1) {
        let boundary = i == 0 || !bytes[i - 1].is_ascii_lowercase();

        if boundary && bytes[i] == b'o' && bytes[i + 1].is_ascii_digit() {
            return true;
        }
    }

    false
}
