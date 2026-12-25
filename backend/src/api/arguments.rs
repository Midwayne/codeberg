use super::{Result, INVALID};
use serde_json::Value;

pub(crate) fn string<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().unwrap_or_default()
}

pub(crate) fn number(args: &Value, key: &str, default: usize) -> usize {
    args[key]
        .as_u64()
        .filter(|v| *v > 0)
        .map_or(default, |v| v as usize)
}

pub(super) fn validate(args: &Value, schema: &Value) -> Result<()> {
    for key in schema["required"].as_array().into_iter().flatten() {
        if args[key.as_str().unwrap()].is_null() {
            return Err(INVALID);
        }
    }

    for (key, value) in args.as_object().ok_or(INVALID)? {
        let valid = match string(&schema["properties"][key], "type") {
            "string" => value.is_string(),
            "integer" => value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            _ => false,
        };

        if !valid {
            return Err(INVALID);
        }
    }

    Ok(())
}
