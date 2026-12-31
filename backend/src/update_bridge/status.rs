use serde_json::Value;

const RELEASE_NOTES: &str = "https://github.com/Midwayne/codeberg/releases/tag/";

fn contains_private(text: &str, private: &[&str]) -> bool {
    private
        .iter()
        .any(|value| !value.is_empty() && text.contains(value))
}

pub(super) fn refusal<'a>(text: &'a str, private: &[&str]) -> &'a str {
    // JavaScript trims the byte-order mark but keeps U+0085.
    let reason =
        text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'));

    if reason.is_empty() || reason.encode_utf16().count() > 200 || contains_private(reason, private)
    {
        return "No update is ready yet.";
    }

    reason
}

pub(super) fn public(body: &str, private: &[&str]) -> Option<Value> {
    let Value::Object(fields) = serde_json::from_str(body).ok()? else {
        return None;
    };

    let state = fields.get("state")?.as_str()?;
    if !matches!(
        state,
        "unsupported"
            | "idle"
            | "checking"
            | "current"
            | "available"
            | "downloading"
            | "ready"
            | "error"
    ) {
        return None;
    }

    fields.get("current")?.as_str()?;
    fields.get("automatic")?.as_bool()?;

    let mut output = serde_json::Map::new();
    for (key, value) in fields {
        let valid = match key.as_str() {
            "state" | "current" | "automatic" => true,
            "latest" | "command" | "message" | "checkedAt" | "next" => value.is_string(),
            "checking" => value.is_boolean(),
            "progress" => (0.0..=1.0).contains(&value.as_f64()?),
            "notesUrl" => value.as_str()?.starts_with(RELEASE_NOTES),
            _ => continue,
        };

        if !valid
            || value
                .as_str()
                .is_some_and(|text| contains_private(text, private))
        {
            return None;
        }

        output.insert(key, value);
    }

    Some(Value::Object(output))
}
