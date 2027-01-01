//! Configuration and timeout parsing matching `agent/src/core/script/config.ts`.

use std::time::Duration;

/// Tool name exposed to the model for running Python orchestration scripts.
pub const SCRIPT_TOOL: &str = "run_script";

/// Maximum concurrent tool calls dispatched from one running script.
pub const MAX_SCRIPT_CALLS_IN_FLIGHT: usize = 16;

/// Configuration for the Python `run_script` executor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptConfig {
    /// Python 3 interpreter command or path.
    pub python: String,

    /// MCP server names whose loaded tools scripts may call without `readOnlyHint`.
    pub mcp_servers: Vec<String>,
}

impl ScriptConfig {
    /// Creates a config pointing at an explicit Python interpreter.
    pub fn new(python: impl Into<String>) -> Self {
        Self {
            python: python.into(),
            mcp_servers: Vec::new(),
        }
    }

    /// Sets trusted MCP server names for `run_script`.
    pub fn with_mcp_servers<I, S>(mut self, servers: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.mcp_servers = servers.into_iter().map(Into::into).collect();

        self
    }

    /// Loads `run_script` configuration from process environment variables.
    ///
    /// Returns `None` unless `CODEBERG_SCRIPT_USE` is explicitly enabled.
    pub fn from_env() -> Option<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Loads `run_script` configuration through an injectable lookup closure.
    pub fn from_lookup<F>(lookup: F) -> Option<Self>
    where
        F: Fn(&str) -> Option<String>,
    {
        if !env_enabled(lookup("CODEBERG_SCRIPT_USE").as_deref()) {
            return None;
        }

        let default_python = if cfg!(windows) { "python" } else { "python3" };
        let python = lookup("CODEBERG_SCRIPT_PYTHON")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| default_python.to_string());

        let mcp_servers = split_list(&lookup("CODEBERG_SCRIPT_MCP").unwrap_or_default());

        Some(Self {
            python,
            mcp_servers,
        })
    }
}

/// Converts optional `timeout_seconds` into a whole-second `Duration`.
pub fn script_timeout(seconds: Option<f64>) -> Option<Duration> {
    let raw = seconds?;

    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }

    let rounded = raw.round().max(1.0) as u64;

    Some(Duration::from_secs(rounded))
}

/// Matches TS `envEnabled`: only `1`, `true`, `on`, or `yes` (case-insensitive) enables opt-ins.
pub(crate) fn env_enabled(value: Option<&str>) -> bool {
    let Some(trimmed) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };

    matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes"
    )
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}
