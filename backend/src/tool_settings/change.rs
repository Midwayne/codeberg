//! Validate and merge a partial preference change. The caller owns persistence and effects.
use super::{
    keys, proactive_choice, stored_preferences, Preferences, PROACTIVE, WEB_DISABLED, WEB_KEYS,
};
use crate::settings;
use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::{json, Value};

pub struct Proposal {
    pub next: Value,
    pub preferences: Preferences,
}

impl Proposal {
    /// Match the existing pretty-printed settings file, including the final newline.
    pub fn document(&self) -> serde_json::Result<String> {
        let mut text = serde_json::to_string_pretty(&Document(&self.next))?;
        text.push('\n');
        Ok(text)
    }
}

struct Document<'a>(&'a Value);

impl Serialize for Document<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut output = serializer.serialize_map(None)?;
        for key in keys().chain(["proactiveChosen"]) {
            if let Some(value) = self.0.get(key) {
                output.serialize_entry(key, value)?;
            }
        }

        output.end()
    }
}

#[derive(Debug)]
pub enum ChangeError {
    BadRequest(String),
    InvalidFile(&'static str),
}

pub fn propose(stored: Option<&str>, change: &Value) -> Result<Proposal, ChangeError> {
    validate(change)?;

    let previous = match stored_preferences(stored) {
        Ok(value) => value,
        Err(_) if keys().any(|key| change[key] == false) => json!({}),
        Err(message) => return Err(ChangeError::InvalidFile(message)),
    };

    let mut next = json!({});
    for key in WEB_KEYS {
        let value = change.get(key).unwrap_or(&previous[key]);
        next[key] = json!(value.as_bool().unwrap_or_default());
    }

    // An old implicit proactive default must keep following the environment.
    let saved = proactive_choice(&previous);
    if let Some(choice) = change[PROACTIVE].as_bool().or(saved) {
        next[PROACTIVE] = json!(choice);
        next["proactiveChosen"] = json!(true);
    }

    Ok(Proposal {
        preferences: Preferences::from_valid(&next),
        next,
    })
}

fn validate(change: &Value) -> Result<(), ChangeError> {
    if !keys().any(|key| change.get(key).is_some()) {
        return Err(ChangeError::BadRequest(
            "Provide webSearch, browserUse, browserVision, or proactive as a boolean.".into(),
        ));
    }

    for key in keys() {
        if change.get(key).is_some_and(|value| !value.is_boolean()) {
            return Err(ChangeError::BadRequest(format!("{key} must be a boolean.")));
        }
    }

    if !settings::not_disabled("CODEBERG_WEB_USE")
        && WEB_KEYS.iter().any(|key| change[*key] == true)
    {
        return Err(ChangeError::BadRequest(WEB_DISABLED.into()));
    }

    Ok(())
}
