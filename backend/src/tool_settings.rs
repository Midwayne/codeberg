//! Resolve Tools snapshots and proposed changes without writing or starting services.
mod change;
#[cfg(unix)]
mod controls;
mod environment;
#[cfg(unix)]
mod owner;
#[cfg(unix)]
mod protocol;

pub use crate::managed_search::Operation;
#[cfg(unix)]
pub use controls::PrivateControls;
#[cfg(unix)]
pub use owner::{Controls, Owner, SettingsError};
#[cfg(unix)]
pub use protocol::private_router;

use crate::{managed_search::PublicStatus, settings};
pub use change::{propose, ChangeError, Proposal};
pub use environment::agent_environment;
use serde_json::{json, Value};
use std::env;

const INVALID: &str = "Saved tool settings are invalid. Open the config directory, repair or remove tool-settings.json, and retry.";

const WEB_DISABLED: &str = "Web access is disabled by CODEBERG_WEB_USE=false.";

const WEB_KEYS: [&str; 3] = ["webSearch", "browserUse", "browserVision"];
const PROACTIVE: &str = "proactive";

fn keys() -> impl Iterator<Item = &'static str> {
    WEB_KEYS.into_iter().chain([PROACTIVE])
}

pub struct Preferences {
    allowed: bool,
    external: Option<String>,
    web_search: bool,
    browser_use: bool,
    browser_vision: bool,
    proactive: bool,
}

impl Preferences {
    pub fn resolve(stored: Option<&str>) -> Result<Self, &'static str> {
        let input = stored_preferences(stored)?;
        Ok(Self::from_valid(&input))
    }

    fn from_valid(input: &Value) -> Self {
        let allowed = settings::not_disabled("CODEBERG_WEB_USE");
        let external = env::var("CODEBERG_SEARXNG_URL")
            .ok()
            .map(|url| url.trim().trim_end_matches('/').to_owned())
            .filter(|url| !url.is_empty());

        let web_search = input["webSearch"] == true;
        let browser_use = input["browserUse"] == true;
        let proactive =
            proactive_choice(input).unwrap_or_else(|| settings::enabled("CODEBERG_PROACTIVE_USE"));

        Self {
            allowed,
            external,
            web_search: allowed && web_search,
            browser_use: allowed && browser_use,
            browser_vision: input["browserVision"] == true,
            proactive,
        }
    }

    pub fn use_managed(&self) -> bool {
        self.web_search && self.external.is_none()
    }

    pub fn snapshot(&self, worker: Option<PublicStatus>) -> Value {
        let provider = match (self.external.is_some(), worker.is_some()) {
            (true, _) => "external",
            (false, true) => "managed",
            (false, false) => "unavailable",
        };
        let state = worker.as_ref().map(|result| result.status.as_str());
        let status = match (self.web_search, self.external.is_some(), state) {
            (true, true, _) => "ready",
            (_, _, Some("error")) => "error",
            (false, _, _) => "disabled",
            (true, false, value) => value.unwrap_or("unavailable"),
        };

        let mut body = json!({
            "webSearch": self.web_search,
            "browserUse": self.browser_use,
            "browserVision": self.browser_vision,
            "proactive": self.proactive,
            "proactiveTokens": budget(),
            "allowed": self.allowed,
            "provider": provider,
            "status": status,
        });

        if !self.allowed {
            body["message"] = json!(WEB_DISABLED);
        } else if let Some(message) = worker.and_then(|result| result.message) {
            body["message"] = Value::String(message);
        }

        body
    }
}

fn stored_preferences(stored: Option<&str>) -> Result<Value, &'static str> {
    let Some(raw) = stored else {
        return Ok(json!({"webSearch": false}));
    };

    let input: Value = serde_json::from_str(raw).map_err(|_| INVALID)?;
    if !input["webSearch"].is_boolean()
        || keys().any(|key| input.get(key).is_some_and(|value| !value.is_boolean()))
    {
        return Err(INVALID);
    }

    Ok(input)
}

fn proactive_choice(input: &Value) -> Option<bool> {
    input["proactive"]
        .as_bool()
        .filter(|_| input["proactiveChosen"] == true)
}

// Match the agent's decimal parseInt, including an optional sign and ignored suffix.
fn budget() -> u32 {
    let raw = settings::word("CODEBERG_PROACTIVE_TOKENS");
    let digits = raw.strip_prefix(['+', '-']).unwrap_or(&raw);
    let length = digits.bytes().take_while(u8::is_ascii_digit).count();
    let end = raw.len() - digits.len() + length;

    match raw[..end].parse::<f64>() {
        Ok(number) if number.is_finite() => number.clamp(256., 32768.) as u32,
        _ => 4096,
    }
}
