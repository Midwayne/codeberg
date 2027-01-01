//! Draft-07 subset JSON Schema validator used for decision inputs and outputs.

use serde_json::{Map, Number, Value};

use super::types::DecisionError;

/// Validates a JSON value against a subset of JSON Schema Draft-07 keywords.
pub fn validate_value_against_schema(value: &Value, schema: &Value) -> Result<(), DecisionError> {
    validate_node(value, schema, "$")
}

fn validate_node(value: &Value, schema: &Value, path: &str) -> Result<(), DecisionError> {
    let Some(obj) = schema.as_object() else {
        return Ok(());
    };

    if let Some(expected_type) = obj.get("type").and_then(Value::as_str) {
        if !matches_type(value, expected_type) {
            return Err(schema_err(path, format!("expected type {expected_type}")));
        }
    }

    if let Some(enum_vals) = obj.get("enum").and_then(Value::as_array) {
        if !enum_vals.iter().any(|allowed| allowed == value) {
            return Err(schema_err(path, "value not in allowed enum set"));
        }
    }

    match value {
        Value::String(s) => validate_string(s, obj, path)?,
        Value::Number(n) => validate_number(n, obj, path)?,
        Value::Array(arr) => validate_array(arr, obj, path)?,
        Value::Object(map) => validate_object(map, obj, path)?,
        Value::Bool(_) | Value::Null => {}
    }

    Ok(())
}

fn validate_string(value: &str, obj: &Map<String, Value>, path: &str) -> Result<(), DecisionError> {
    let len = value.chars().count() as u64;

    if let Some(min) = obj.get("minLength").and_then(Value::as_u64) {
        if len < min {
            return Err(schema_err(path, format!("length {len} < minLength {min}")));
        }
    }

    if let Some(max) = obj.get("maxLength").and_then(Value::as_u64) {
        if len > max {
            return Err(schema_err(path, format!("length {len} > maxLength {max}")));
        }
    }

    Ok(())
}

fn validate_number(
    value: &Number,
    obj: &Map<String, Value>,
    path: &str,
) -> Result<(), DecisionError> {
    let Some(num) = value.as_f64() else {
        return Err(schema_err(path, "number is not representable"));
    };

    if let Some(min) = obj.get("minimum").and_then(Value::as_f64) {
        if num < min {
            return Err(schema_err(path, format!("value {num} < minimum {min}")));
        }
    }

    if let Some(max) = obj.get("maximum").and_then(Value::as_f64) {
        if num > max {
            return Err(schema_err(path, format!("value {num} > maximum {max}")));
        }
    }

    Ok(())
}

fn validate_array(
    arr: &[Value],
    obj: &Map<String, Value>,
    path: &str,
) -> Result<(), DecisionError> {
    let len = arr.len() as u64;

    if let Some(min) = obj.get("minItems").and_then(Value::as_u64) {
        if len < min {
            return Err(schema_err(path, format!("items {len} < minItems {min}")));
        }
    }

    if let Some(max) = obj.get("maxItems").and_then(Value::as_u64) {
        if len > max {
            return Err(schema_err(path, format!("items {len} > maxItems {max}")));
        }
    }

    if let Some(item_schema) = obj.get("items") {
        for (idx, item) in arr.iter().enumerate() {
            validate_node(item, item_schema, &format!("{path}[{idx}]"))?;
        }
    }

    Ok(())
}

fn validate_object(
    map: &Map<String, Value>,
    obj: &Map<String, Value>,
    path: &str,
) -> Result<(), DecisionError> {
    if let Some(required) = obj.get("required").and_then(Value::as_array) {
        for req in required.iter().filter_map(Value::as_str) {
            if !map.contains_key(req) {
                return Err(schema_err(path, format!("missing required field '{req}'")));
            }
        }
    }

    let properties = obj.get("properties").and_then(Value::as_object);
    let forbid_extra = obj.get("additionalProperties") == Some(&Value::Bool(false));

    for (key, val) in map {
        match properties.and_then(|p| p.get(key)) {
            Some(prop_schema) => validate_node(val, prop_schema, &format!("{path}.{key}"))?,
            None if forbid_extra => {
                return Err(schema_err(path, format!("unexpected field '{key}'")));
            }
            None => {}
        }
    }

    Ok(())
}

fn matches_type(value: &Value, expected: &str) -> bool {
    match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => true,
    }
}

fn schema_err(path: &str, msg: impl Into<String>) -> DecisionError {
    DecisionError::SchemaInvalid(format!("{path}: {}", msg.into()))
}
