//! Private values for a chat turn. Never include the worker URL in browser responses.
use super::Preferences;
use crate::managed_search::PublicStatus;
use std::collections::BTreeMap;

pub fn agent_environment(
    path: &str,
    preferences: Option<&Preferences>,
    worker: Option<&PublicStatus>,
) -> BTreeMap<&'static str, String> {
    let endpoint = preferences
        .filter(|prefs| prefs.web_search)
        .and_then(|prefs| {
            prefs
                .external
                .as_deref()
                .or_else(|| worker?.worker_url.as_deref())
        })
        .unwrap_or_default();

    BTreeMap::from([
        (
            "CODEBERG_WEB_SEARCH_USE",
            (!endpoint.is_empty()).to_string(),
        ),
        ("CODEBERG_SEARXNG_URL", endpoint.to_owned()),
        (
            "CODEBERG_BROWSER_USE",
            preferences.is_some_and(|p| p.browser_use).to_string(),
        ),
        (
            "CODEBERG_BROWSER_VISION",
            preferences.is_some_and(|p| p.browser_vision).to_string(),
        ),
        ("CODEBERG_BROWSER_SETTINGS_PATH", path.to_owned()),
        (
            "CODEBERG_PROACTIVE_USE",
            preferences.is_some_and(|p| p.proactive).to_string(),
        ),
    ])
}
