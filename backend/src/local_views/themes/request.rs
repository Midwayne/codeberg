use super::super::{LocalViewError, LocalViewResult};
use serde::Serialize;
use serde_json::{Map, Value};

pub const MAX_THEME_PROMPT_CHARS: usize = 600;
pub const MAX_THEME_BASE_CHARS: usize = 160_000;

/// Validated generation request forwarded to the on-demand Node worker (never executed locally).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ThemeGenerateRequest {
    pub prompt: String,
    pub animated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<Map<String, Value>>,
}

/// Validate a `POST /api/themes/generate` payload before routing it to the on-demand worker.
pub fn validate_generate_request(value: &Value) -> LocalViewResult<ThemeGenerateRequest> {
    let Some(obj) = value.as_object() else {
        return Err(LocalViewError::bad_request(
            "Send the theme request as a JSON object.",
        ));
    };

    let prompt = obj
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");

    if prompt.is_empty() {
        return Err(LocalViewError::bad_request("Describe the theme you want."));
    }

    if prompt.chars().count() > MAX_THEME_PROMPT_CHARS {
        return Err(LocalViewError::bad_request(format!(
            "Keep the description to at most {MAX_THEME_PROMPT_CHARS} characters."
        )));
    }

    let animated = obj.get("animated").and_then(Value::as_bool) != Some(false);
    let base = match obj.get("base") {
        None | Some(Value::Null) => None,
        Some(Value::Object(map)) => {
            let encoded = serde_json::to_string(map).unwrap_or_default();
            if encoded.len() > MAX_THEME_BASE_CHARS {
                return Err(LocalViewError::bad_request(
                    "The theme to change is too large.",
                ));
            }
            Some(map.clone())
        }
        Some(_) => {
            return Err(LocalViewError::bad_request(
                "Send the theme to change as an object.",
            ));
        }
    };

    Ok(ThemeGenerateRequest {
        prompt: prompt.to_owned(),
        animated,
        base,
    })
}
