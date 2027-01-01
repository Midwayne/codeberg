//! Configuration and environment isolation for Browser Use supervision.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use super::protocol::BrowserUsageSink;
use crate::tools::script::env_enabled;
use crate::tools::web::env_flag;

/// Pinned upstream `browser-use` package version matching `agent/src/core/browser/config.ts`.
pub const BROWSER_USE_VERSION: &str = "0.13.11";

const ALLOWED_WORKER_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "LOCALAPPDATA",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "UV_CACHE_DIR",
];

/// Configuration controlling Browser Use workers, vision gating, and spend tracking.
#[derive(Clone)]
pub struct BrowserConfig {
    pub enabled: bool,
    pub provider: String,
    pub model: String,
    pub vision: bool,
    pub has_vision: bool,
    pub headless: bool,
    pub uv_bin: String,
    pub settings_path: Option<PathBuf>,
    pub worker_command: Option<Vec<String>>,
    pub env: BTreeMap<String, String>,
    pub on_usage: Option<Arc<dyn BrowserUsageSink>>,
    pub default_project_id: String,
    pub default_chat_id: String,
}

impl BrowserConfig {
    /// Creates a config targeting `provider` and `model` with conservative defaults.
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            enabled: false,
            provider: provider.into(),
            model: model.into(),
            vision: false,
            has_vision: false,
            headless: browser_headless_enabled(|key| std::env::var(key).ok()),
            uv_bin: std::env::var("CODEBERG_BROWSER_UV")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "uv".to_string()),
            settings_path: None,
            worker_command: None,
            env: BTreeMap::new(),
            on_usage: None,
            default_project_id: "default".to_string(),
            default_chat_id: "default".to_string(),
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_vision(mut self, vision: bool) -> Self {
        self.vision = vision;
        self
    }

    pub fn with_has_vision(mut self, has_vision: bool) -> Self {
        self.has_vision = has_vision;
        self
    }

    pub fn with_headless(mut self, headless: bool) -> Self {
        self.headless = headless;
        self
    }

    pub fn with_settings_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.settings_path = Some(path.into());
        self
    }

    /// Overrides the spawned worker command (defaults to `uv run ... browser-use`).
    pub fn with_worker_command<I, S>(mut self, command: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.worker_command = Some(command.into_iter().map(Into::into).collect());
        self
    }

    pub fn with_usage_sink(mut self, sink: Arc<dyn BrowserUsageSink>) -> Self {
        self.on_usage = Some(sink);
        self
    }

    pub fn with_env_var(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }
}

/// Returns `true` when Browser Use is opted in and web tools are not explicitly disabled.
pub fn browser_enabled<F>(lookup: F) -> bool
where
    F: Fn(&str) -> Option<String>,
{
    env_enabled(lookup("CODEBERG_BROWSER_USE").as_deref())
        && env_flag(lookup("CODEBERG_WEB_USE").as_deref(), true)
}

/// Returns `true` when screenshot vision input is explicitly enabled.
pub fn browser_vision_enabled<F>(lookup: F) -> bool
where
    F: Fn(&str) -> Option<String>,
{
    env_enabled(lookup("CODEBERG_BROWSER_VISION").as_deref())
}

/// Returns `true` when headless browser mode is explicitly enabled via `CODEBERG_BROWSER_HEADLESS`.
pub fn browser_headless_enabled<F>(lookup: F) -> bool
where
    F: Fn(&str) -> Option<String>,
{
    env_enabled(lookup("CODEBERG_BROWSER_HEADLESS").as_deref())
}

/// Builds an isolated environment containing only allowed runtime vars and the active provider key
/// from `source_env`, without falling back to global process environment variables.
pub fn worker_environment(
    source_env: &BTreeMap<String, String>,
    provider: &str,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();

    for key in ALLOWED_WORKER_ENV {
        if let Some(value) = source_env.get(*key) {
            out.insert((*key).to_string(), value.clone());
        }
    }

    match provider {
        "openai" => copy_env(source_env, &mut out, "OPENAI_API_KEY"),
        "anthropic" => copy_env(source_env, &mut out, "ANTHROPIC_API_KEY"),
        "google" | "gemini" => {
            if let Some(value) = non_empty_env(source_env, "GOOGLE_GENERATIVE_AI_API_KEY") {
                out.insert("GOOGLE_GENERATIVE_AI_API_KEY".to_string(), value.to_owned());
            } else if let Some(value) = non_empty_env(source_env, "GEMINI_API_KEY") {
                out.insert("GOOGLE_GENERATIVE_AI_API_KEY".to_string(), value.to_owned());
                out.insert("GEMINI_API_KEY".to_string(), value.to_owned());
            }
        }
        _ => {}
    }

    out.insert("ANONYMIZED_TELEMETRY".to_string(), "false".to_string());
    out.insert("BROWSER_USE_CLOUD_SYNC".to_string(), "false".to_string());
    out.insert("BROWSER_USE_LOGGING_LEVEL".to_string(), "error".to_string());
    out.insert("BROWSER_USE_SETUP_LOGGING".to_string(), "false".to_string());
    out.insert("PYTHONUNBUFFERED".to_string(), "1".to_string());

    out
}

fn copy_env(source: &BTreeMap<String, String>, target: &mut BTreeMap<String, String>, key: &str) {
    if let Some(value) = source.get(key) {
        target.insert(key.to_string(), value.clone());
    }
}

fn non_empty_env<'a>(source: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    source
        .get(key)
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
}
