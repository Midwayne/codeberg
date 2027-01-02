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

/// Parsed non-secret runtime settings for the native standalone browser runtime.
#[derive(Clone)]
pub(crate) struct StandaloneEnv {
    pub web_root: Option<PathBuf>,
    pub store_mode: StoreMode,
    pub demo_mode: bool,
    pub default_model: Option<String>,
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
            extensions_env,
            user_home,
        }
    }
}
