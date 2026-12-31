//! Resolve a read-only Tools snapshot without restoring services or changing preferences.
use crate::{managed_search::PublicStatus, settings};
use serde_json::{json, Value};
use std::env;

const INVALID: &str = "Saved tool settings are invalid. Open the config directory, repair or remove tool-settings.json, and retry.";

pub struct Preferences {
    allowed: bool,
    external: bool,
    web_search: bool,
    browser_use: bool,
    browser_vision: bool,
    proactive: bool,
}

impl Preferences {
    pub fn resolve(stored: Option<&str>) -> Result<Self, &'static str> {
        let input = match stored {
            Some(raw) => serde_json::from_str(raw).map_err(|_| INVALID)?,
            None => json!({"webSearch":false}),
        };

        let allowed = settings::not_disabled("CODEBERG_WEB_USE");
        let external = env::var("CODEBERG_SEARXNG_URL")
            .is_ok_and(|url| !url.trim().trim_end_matches('/').is_empty());

        let web_search = input["webSearch"].as_bool().ok_or(INVALID)?;
        let browser_use = preference(&input, "browserUse")?.unwrap_or_default();
        let proactive = preference(&input, "proactive")?
            .filter(|_| input["proactiveChosen"] == true)
            .unwrap_or_else(|| settings::enabled("CODEBERG_PROACTIVE_USE"));

        Ok(Self {
            allowed,
            external,
            web_search: allowed && web_search,
            browser_use: allowed && browser_use,
            browser_vision: preference(&input, "browserVision")?.unwrap_or_default(),
            proactive,
        })
    }

    pub fn use_managed(&self) -> bool {
        self.web_search && !self.external
    }

    pub fn snapshot(&self, worker: Option<PublicStatus>) -> Value {
        let provider = match (self.external, worker.is_some()) {
            (true, _) => "external",
            (false, true) => "managed",
            (false, false) => "unavailable",
        };
        let state = worker.as_ref().map(|result| result.status.as_str());
        let status = match (self.web_search, self.external, state) {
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
            body["message"] = json!("Web access is disabled by CODEBERG_WEB_USE=false.");
        } else if let Some(message) = worker.and_then(|result| result.message) {
            body["message"] = Value::String(message);
        }

        body
    }
}

fn preference(input: &Value, key: &str) -> Result<Option<bool>, &'static str> {
    input
        .get(key)
        .map(|value| value.as_bool().ok_or(INVALID))
        .transpose()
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
