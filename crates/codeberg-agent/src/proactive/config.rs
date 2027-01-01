//! Opt-in proactive think-ahead configuration matching `agent/src/core/proactive/config.ts`.

/// Output tokens allowed per background wait when `CODEBERG_PROACTIVE_TOKENS` is unset.
pub const DEFAULT_PROACTIVE_TOKENS: usize = 4_096;

const MIN_TOKENS: usize = 256;
const MAX_TOKENS: usize = 32_768;

/// Configuration enabling proactive reasoning while waiting on background jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProactiveConfig {
    pub max_output_tokens: usize,
}

impl Default for ProactiveConfig {
    fn default() -> Self {
        Self {
            max_output_tokens: DEFAULT_PROACTIVE_TOKENS,
        }
    }
}

/// Resolves proactive config from an environment lookup closure.
///
/// Returns `None` unless `CODEBERG_PROACTIVE_USE` is truthy (`1`, `true`, `yes`, `on`).
pub fn proactive_config<F>(env: F) -> Option<ProactiveConfig>
where
    F: Fn(&str) -> Option<String>,
{
    let enabled = env("CODEBERG_PROACTIVE_USE")
        .as_deref()
        .is_some_and(is_env_enabled);

    if !enabled {
        return None;
    }

    let raw_budget = env("CODEBERG_PROACTIVE_TOKENS");
    let max_output_tokens = proactive_budget(raw_budget.as_deref());

    Some(ProactiveConfig { max_output_tokens })
}

/// Parses and clamps `CODEBERG_PROACTIVE_TOKENS` to `[256, 32_768]`.
pub fn proactive_budget(raw: Option<&str>) -> usize {
    let Some(value) = raw.map(str::trim) else {
        return DEFAULT_PROACTIVE_TOKENS;
    };

    let Ok(parsed) = value.parse::<usize>() else {
        return DEFAULT_PROACTIVE_TOKENS;
    };

    parsed.clamp(MIN_TOKENS, MAX_TOKENS)
}

fn is_env_enabled(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}
