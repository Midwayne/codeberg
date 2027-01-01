//! Environment configuration for the standalone browser runtime.
use codeberg_d::session_store::StoreMode;
use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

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

/// Parsed non-secret runtime settings for the native standalone browser runtime.
#[derive(Clone)]
pub(crate) struct StandaloneEnv {
    pub web_root: Option<PathBuf>,
    pub store_mode: StoreMode,
    pub demo_mode: bool,
    pub default_model: Option<String>,
    pub providers: ProviderPresence,
    pub extensions_env: BTreeMap<String, String>,
    pub user_home: PathBuf,
}

impl StandaloneEnv {
    pub(crate) fn from_env(home: &Path) -> Self {
        let web_root = env::var_os("CODEBERG_WEB_ROOT")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);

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

        Self {
            web_root,
            store_mode,
            demo_mode,
            default_model,
            providers: ProviderPresence::from_env(demo_mode),
            extensions_env,
            user_home,
        }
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
