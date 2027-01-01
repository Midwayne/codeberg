//! Environment configuration and strict secret-forwarding allowlist for standalone mode.
use codeberg_d::execution::ExecutionConfig;
use codeberg_d::session_store::StoreMode;
use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) const DEFAULT_IDLE_TIMEOUT_MS: u64 = 300_000;

/// Only these environment variables are forwarded into the supervised Node worker.
const WORKER_ENV_ALLOWLIST: [&str; 19] = [
    "CODEBERG_MODEL",
    "CODEBERG_WEB_USE",
    "CODEBERG_LEARNING_USE",
    "CODEBERG_SEARXNG_URL",
    "CODEBERG_MCP_USE",
    "CODEBERG_MCP_CONFIG",
    "CODEBERG_DBMCP_USE",
    "CODEBERG_DBMCP_SPEC",
    "CODEBERG_DBMCP_BIN",
    "CODEBERG_SCRIPT_USE",
    "CODEBERG_SCRIPT_PYTHON",
    "CODEBERG_SCRIPT_MCP",
    "CODEBERG_DEMO_DELAY_MS",
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "TYPESAFE_API_KEY",
    "OPENROUTER_API_KEY",
    "CLOUDFLARE_API_TOKEN",
    "GOOGLE_GENERATIVE_AI_API_KEY",
];

/// Non-secret extension settings inspected locally for `GET /api/extensions`.
const EXTENSIONS_ENV_KEYS: [&str; 5] = [
    "CODEBERG_MCP_USE",
    "CODEBERG_MCP_CONFIG",
    "CODEBERG_DBMCP_USE",
    "CODEBERG_DBMCP_SPEC",
    "CODEBERG_DBMCP_BIN",
];

/// Boolean credential availability without retaining secret values in request state.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ProviderPresence {
    pub openai: bool,
    pub anthropic: bool,
    pub google: bool,
    pub openrouter: bool,
    pub cloudflare: bool,
    pub typesafe: bool,
    pub demo: bool,
}

impl ProviderPresence {
    pub(crate) fn from_env(demo_mode: bool) -> Self {
        Self {
            openai: has_env("OPENAI_API_KEY"),
            anthropic: has_env("ANTHROPIC_API_KEY"),
            google: has_env("GOOGLE_GENERATIVE_AI_API_KEY"),
            openrouter: has_env("OPENROUTER_API_KEY"),
            cloudflare: has_env("CLOUDFLARE_API_TOKEN"),
            typesafe: has_env("TYPESAFE_API_KEY"),
            demo: demo_mode,
        }
    }

    pub(crate) fn is_available(self, provider: &str) -> bool {
        match provider {
            "openai" => self.openai,
            "anthropic" => self.anthropic,
            "google" => self.google,
            "openrouter" => self.openrouter,
            "cloudflare" => self.cloudflare,
            "typesafe" => self.typesafe,
            "demo" => self.demo,
            _ => true,
        }
    }

    pub(crate) fn missing_env(self, provider: &str) -> Vec<&'static str> {
        match provider {
            "openai" if !self.openai => vec!["OPENAI_API_KEY"],
            "anthropic" if !self.anthropic => vec!["ANTHROPIC_API_KEY"],
            "google" if !self.google => vec!["GOOGLE_GENERATIVE_AI_API_KEY"],
            "openrouter" if !self.openrouter => vec!["OPENROUTER_API_KEY"],
            "cloudflare" if !self.cloudflare => vec!["CLOUDFLARE_API_TOKEN"],
            "typesafe" if !self.typesafe => vec!["TYPESAFE_API_KEY"],
            _ => Vec::new(),
        }
    }
}

/// Execution runtime selected for chat turns, theme generation, and codebase studies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ExecutionEngine {
    #[default]
    Native,
    Node,
}

impl ExecutionEngine {
    pub(crate) fn from_env() -> Self {
        Self::parse(env::var("CODEBERG_EXECUTION_ENGINE").ok().as_deref())
    }

    pub(crate) fn parse(raw: Option<&str>) -> Self {
        match raw
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("node") => Self::Node,
            _ => Self::Native,
        }
    }
}

/// Parsed non-secret runtime settings alongside the sealed `ExecutionConfig`.
#[derive(Clone)]
pub(crate) struct StandaloneEnv {
    pub web_root: Option<PathBuf>,
    pub store_mode: StoreMode,
    pub demo_mode: bool,
    pub execution_engine: ExecutionEngine,
    pub default_model: Option<String>,
    pub providers: ProviderPresence,
    pub extensions_env: BTreeMap<String, String>,
    pub user_home: PathBuf,
    pub execution_configured: bool,
}

impl StandaloneEnv {
    pub(crate) fn from_env(home: &Path, daemon_url: String) -> (Self, ExecutionConfig) {
        let web_root = env::var_os("CODEBERG_WEB_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);

        let node_raw = env::var_os("CODEBERG_NODE_BIN")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("node"));
        let node_bin = resolve_executable(node_raw);

        let bundle_path = env::var_os("CODEBERG_EXECUTION_SCRIPT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_default();
        let execution_configured = !bundle_path.as_os_str().is_empty();

        let execution_engine = ExecutionEngine::from_env();

        let idle_ms = env::var("CODEBERG_EXECUTION_IDLE_MS")
            .ok()
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .filter(|&value| value > 0)
            .unwrap_or(DEFAULT_IDLE_TIMEOUT_MS);

        let demo_mode = env::var("CODEBERG_DEMO_AGENT")
            .ok()
            .is_some_and(|value| value.trim() == "1");

        let default_model = env::var("CODEBERG_MODEL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());

        let store_mode = match env::var("CODEBERG_SESSION_BACKEND")
            .ok()
            .as_deref()
            .map(str::trim)
        {
            Some("sqlite") => StoreMode::Sqlite,
            Some("json") => StoreMode::Json,
            _ => StoreMode::Auto,
        };

        let mut extra_env = Vec::new();
        for key in WORKER_ENV_ALLOWLIST {
            if let Ok(value) = env::var(key) {
                if !value.is_empty() {
                    extra_env.push((key.to_owned(), value));
                }
            }
        }

        let mut extensions_env = BTreeMap::new();
        for key in EXTENSIONS_ENV_KEYS {
            if let Ok(value) = env::var(key) {
                if !value.is_empty() {
                    extensions_env.insert(key.to_owned(), value);
                }
            }
        }

        let user_home = env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .or_else(|| env::var_os("USERPROFILE").filter(|value| !value.is_empty()))
            .map(PathBuf::from)
            .unwrap_or_else(|| home.to_path_buf());

        let mut exec = ExecutionConfig::new(node_bin, bundle_path, home.to_path_buf());
        exec.daemon_url = Some(daemon_url);
        exec.idle_timeout = Duration::from_millis(idle_ms);
        exec.demo_mode = demo_mode;
        exec.extra_env = extra_env;

        let settings = Self {
            web_root,
            store_mode,
            demo_mode,
            execution_engine,
            default_model,
            providers: ProviderPresence::from_env(demo_mode),
            extensions_env,
            user_home,
            execution_configured,
        };

        (settings, exec)
    }
}

pub(crate) fn resolve_daemon_url(search_port: u16) -> String {
    env::var("CODEBERG_DAEMON_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("http://127.0.0.1:{search_port}"))
}

fn has_env(name: &str) -> bool {
    env::var(name)
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
}

fn resolve_executable(path: PathBuf) -> PathBuf {
    if path.components().count() > 1 {
        return path;
    }

    let Some(paths) = env::var_os("PATH") else {
        return path;
    };

    for dir in env::split_paths(&paths) {
        let candidate = dir.join(&path);
        if candidate.is_file() {
            return candidate;
        }
    }

    path
}
