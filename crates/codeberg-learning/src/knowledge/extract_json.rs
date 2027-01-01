//! Tolerant JSON extraction from fenced or prose-wrapped model replies.

use serde_json::Value;

use crate::error::LearningError;

/// Parses the first JSON object from a model reply, tolerating prose and code fences.
pub fn parse_model_json(raw: &str, source: &str) -> Result<Value, LearningError> {
    if let Some(fenced) = extract_fenced_block(raw) {
        if let Ok(value) = serde_json::from_str::<Value>(fenced.trim()) {
            return Ok(value);
        }
    }

    if let Ok(value) = serde_json::from_str::<Value>(raw.trim()) {
        return Ok(value);
    }

    for candidate in scan_json_objects(raw) {
        if let Ok(value) = serde_json::from_str::<Value>(&candidate) {
            return Ok(value);
        }
    }

    let detail = if raw.trim().is_empty() {
        "an empty response".to_owned()
    } else {
        format!("malformed JSON ({} chars)", raw.len())
    };

    Err(LearningError::InvalidInput(format!(
        "{source} returned {detail}"
    )))
}

fn extract_fenced_block(raw: &str) -> Option<&str> {
    let start = raw.find("```")?;
    let after = &raw[start + 3..];
    let body_start = after.find('\n')? + 1;
    let body = &after[body_start..];
    let end = body.find("```")?;

    Some(&body[..end])
}

fn scan_json_objects(raw: &str) -> Vec<String> {
    let mut objects = Vec::new();
    let mut start: Option<usize> = None;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (idx, ch) in raw.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }

            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(idx);
                }

                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;

                if depth == 0 {
                    if let Some(begin) = start.take() {
                        objects.push(raw[begin..=idx].to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    objects
}
