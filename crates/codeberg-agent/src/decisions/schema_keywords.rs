//! Draft-07 JSON Schema primitive, array, object, and `$ref` pointer helpers.

use regex::Regex;
use serde_json::{Map, Number, Value};

use super::schema_validate::validate_node;
use super::types::DecisionError;

pub(super) fn resolve_local_ref<'a>(
    root: &'a Value,
    ref_str: &str,
    path: &str,
) -> Result<&'a Value, DecisionError> {
    if ref_str == "#" {
        return Ok(root);
    }

    let Some(pointer) = ref_str.strip_prefix("#/") else {
        return Err(schema_err(
            path,
            format!("unsupported non-local $ref '{ref_str}'"),
        ));
    };

    let mut current = root;

    for raw_part in pointer.split('/') {
        let part = raw_part.replace("~1", "/").replace("~0", "~");

        current = match current {
            Value::Object(map) => map.get(&part),
            Value::Array(arr) => part.parse::<usize>().ok().and_then(|idx| arr.get(idx)),
            _ => None,
        }
        .ok_or_else(|| schema_err(path, format!("unresolved $ref '{ref_str}'")))?;
    }

    Ok(current)
}

pub(super) fn validate_type(
    value: &Value,
    type_decl: &Value,
    path: &str,
) -> Result<(), DecisionError> {
    match type_decl {
        Value::String(expected) => {
            if !matches_single_type(value, expected, path)? {
                return Err(schema_err(path, format!("expected type {expected}")));
            }
            Ok(())
        }
        Value::Array(list) => {
            if list.is_empty() {
                return Err(schema_err(path, "empty type array"));
            }

            let mut matched = false;

            for item in list {
                let Some(name) = item.as_str() else {
                    return Err(schema_err(path, "non-string entry in schema type array"));
                };

                if matches_single_type(value, name, path)? {
                    matched = true;
                }
            }

            if !matched {
                return Err(schema_err(path, "value did not match any allowed type"));
            }

            Ok(())
        }
        _ => Err(schema_err(path, "invalid schema type declaration")),
    }
}

fn matches_single_type(value: &Value, expected: &str, path: &str) -> Result<bool, DecisionError> {
    let ok = match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64()
                || value.is_u64()
                || value
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n.fract() == 0.0)
        }
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        unknown => {
            return Err(schema_err(path, format!("unknown schema type '{unknown}'")));
        }
    };

    Ok(ok)
}

pub(super) fn validate_string(
    value: &str,
    obj: &Map<String, Value>,
    path: &str,
) -> Result<(), DecisionError> {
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

    if let Some(pat) = obj.get("pattern").and_then(Value::as_str) {
        let re = Regex::new(pat)
            .map_err(|err| schema_err(path, format!("invalid regex pattern '{pat}': {err}")))?;

        if !re.is_match(value) {
            return Err(schema_err(
                path,
                format!("string does not match pattern '{pat}'"),
            ));
        }
    }

    Ok(())
}

pub(super) fn validate_number(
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

    if let Some(ex_min) = obj.get("exclusiveMinimum").and_then(Value::as_f64) {
        if num <= ex_min {
            return Err(schema_err(
                path,
                format!("value {num} <= exclusiveMinimum {ex_min}"),
            ));
        }
    }

    if let Some(ex_max) = obj.get("exclusiveMaximum").and_then(Value::as_f64) {
        if num >= ex_max {
            return Err(schema_err(
                path,
                format!("value {num} >= exclusiveMaximum {ex_max}"),
            ));
        }
    }

    if let Some(divisor) = obj.get("multipleOf").and_then(Value::as_f64) {
        if !divisor.is_finite() || divisor <= 0.0 {
            return Err(schema_err(path, "multipleOf must be a positive number"));
        }

        let quotient = num / divisor;
        let tolerance = 1e-9 * quotient.abs().max(1.0);

        if !quotient.is_finite() || (quotient - quotient.round()).abs() > tolerance {
            return Err(schema_err(
                path,
                format!("value {num} is not a multiple of {divisor}"),
            ));
        }
    }

    Ok(())
}

pub(super) fn validate_array(
    arr: &[Value],
    obj: &Map<String, Value>,
    root: &Value,
    path: &str,
    depth: usize,
    remaining_steps: &mut usize,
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

    if obj.get("uniqueItems") == Some(&Value::Bool(true)) {
        for (i, left) in arr.iter().enumerate() {
            if arr[i + 1..].iter().any(|right| left == right) {
                return Err(schema_err(path, "array items must be unique"));
            }
        }
    }

    if let Some(item_schema) = obj.get("items") {
        for (idx, item) in arr.iter().enumerate() {
            validate_node(
                item,
                item_schema,
                root,
                &format!("{path}[{idx}]"),
                depth + 1,
                remaining_steps,
            )?;
        }
    }

    Ok(())
}

pub(super) fn validate_object(
    map: &Map<String, Value>,
    obj: &Map<String, Value>,
    root: &Value,
    path: &str,
    depth: usize,
    remaining_steps: &mut usize,
) -> Result<(), DecisionError> {
    if let Some(required) = obj.get("required").and_then(Value::as_array) {
        for req in required.iter().filter_map(Value::as_str) {
            if !map.contains_key(req) {
                return Err(schema_err(path, format!("missing required field '{req}'")));
            }
        }
    }

    let properties = obj.get("properties").and_then(Value::as_object);
    let additional = obj.get("additionalProperties");

    for (key, val) in map {
        let field_path = format!("{path}.{key}");

        match properties.and_then(|p| p.get(key)) {
            Some(prop_schema) => validate_node(
                val,
                prop_schema,
                root,
                &field_path,
                depth + 1,
                remaining_steps,
            )?,
            None => match additional {
                Some(Value::Bool(false)) => {
                    return Err(schema_err(path, format!("unexpected field '{key}'")));
                }
                Some(Value::Bool(true)) | None => {}
                Some(extra_schema) => validate_node(
                    val,
                    extra_schema,
                    root,
                    &field_path,
                    depth + 1,
                    remaining_steps,
                )?,
            },
        }
    }

    Ok(())
}

pub(super) fn schema_err(path: &str, msg: impl Into<String>) -> DecisionError {
    DecisionError::SchemaInvalid(format!("{path}: {}", msg.into()))
}
