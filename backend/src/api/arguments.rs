use super::{Result, INVALID};
use serde_json::{Map, Value};

pub(crate) fn string<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().unwrap_or_default()
}

/// A positive integer argument. Missing, zero and negative values use `default`.
pub(crate) fn number(args: &Value, key: &str, default: usize) -> usize {
    args[key]
        .as_u64()
        .filter(|v| *v > 0)
        .map_or(default, |v| v as usize)
}

/// Check arguments against a tool schema and return the ones it uses. Model
/// tool calls often send `null` for optional fields or extra keys, so both
/// are dropped rather than rejected; only a value of the wrong type fails.
pub(super) fn validate(args: &Value, schema: &Value) -> Result<Value> {
    let object = match args {
        Value::Object(object) => object,
        Value::Null => &Map::new(),
        _ => return Err(INVALID.with("args must be a JSON object")),
    };

    let mut clean = Map::new();

    for (key, value) in object.iter().filter(|(_, value)| !value.is_null()) {
        let Some(kind) = schema["properties"][key]["type"].as_str() else {
            continue;
        };

        let value = conform(value, kind)
            .ok_or_else(|| INVALID.with(format!("argument {key:?} must be of type {kind}")))?;
        clean.insert(key.clone(), value);
    }

    for key in schema["required"].as_array().into_iter().flatten() {
        let key = key.as_str().unwrap_or_default();

        if !clean.contains_key(key) {
            return Err(INVALID.with(format!("missing required argument {key:?}")));
        }
    }

    Ok(Value::Object(clean))
}

/// The value when it has the schema type. Whole-number floats such as `5.0`
/// count as integers.
fn conform(value: &Value, kind: &str) -> Option<Value> {
    let valid = match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "integer" if value.is_i64() || value.is_u64() => true,
        "integer" => {
            let whole = value
                .as_f64()
                .filter(|v| v.fract() == 0.0 && v.abs() < 9e15)?;
            return Some(Value::from(whole as i64));
        }
        _ => true,
    };

    valid.then(|| value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nulls_and_unknown_keys_are_dropped_but_wrong_types_fail() {
        let schema = json!({
            "properties": {"path": {"type": "string"}, "limit": {"type": "integer"}},
            "required": ["path"],
        });

        let args = json!({"path": "a", "limit": null, "extra": 1});
        assert_eq!(validate(&args, &schema).unwrap(), json!({"path": "a"}));

        assert_eq!(
            validate(&json!({"path": "a", "limit": 5.0}), &schema).unwrap()["limit"],
            5
        );
        assert_eq!(number(&json!({"limit": -3}), "limit", 20), 20);

        assert!(validate(&json!({"path": 1}), &schema).is_err());
        assert!(validate(&json!({"path": null}), &schema).is_err());
    }
}
