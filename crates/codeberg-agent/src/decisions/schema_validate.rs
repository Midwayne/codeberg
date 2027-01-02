//! Draft-07 JSON Schema validator used for decision inputs and outputs.

use serde_json::{Map, Value};

use super::schema_keywords::{
    resolve_local_ref, schema_err, validate_array, validate_number, validate_object,
    validate_string, validate_type,
};
use super::types::DecisionError;

const MAX_SCHEMA_DEPTH: usize = 64;
const MAX_SCHEMA_STEPS: usize = 10_000;

/// Validates a JSON value against JSON Schema Draft-07 keywords.
pub fn validate_value_against_schema(value: &Value, schema: &Value) -> Result<(), DecisionError> {
    let mut remaining_steps = MAX_SCHEMA_STEPS;
    validate_node(value, schema, schema, "$", 0, &mut remaining_steps)
}

pub(super) fn validate_node(
    value: &Value,
    schema: &Value,
    root: &Value,
    path: &str,
    depth: usize,
    remaining_steps: &mut usize,
) -> Result<(), DecisionError> {
    if *remaining_steps == 0 {
        return Err(schema_err(path, "schema validation step budget exceeded"));
    }

    *remaining_steps -= 1;

    if depth > MAX_SCHEMA_DEPTH {
        return Err(schema_err(path, "schema nesting/$ref depth limit exceeded"));
    }

    match schema {
        Value::Bool(true) => Ok(()),
        Value::Bool(false) => Err(schema_err(path, "value rejected by false schema")),
        Value::Object(obj) => {
            validate_object_schema(value, obj, root, path, depth, remaining_steps)
        }
        _ => Err(schema_err(path, "schema must be an object or boolean")),
    }
}

fn validate_object_schema(
    value: &Value,
    obj: &Map<String, Value>,
    root: &Value,
    path: &str,
    depth: usize,
    remaining_steps: &mut usize,
) -> Result<(), DecisionError> {
    if let Some(ref_str) = obj.get("$ref").and_then(Value::as_str) {
        let target = resolve_local_ref(root, ref_str, path)?;
        return validate_node(value, target, root, path, depth + 1, remaining_steps);
    }

    if let Some(type_decl) = obj.get("type") {
        validate_type(value, type_decl, path)?;
    }

    if let Some(const_val) = obj.get("const") {
        if value != const_val {
            return Err(schema_err(path, "value does not match const"));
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
        Value::Array(arr) => validate_array(arr, obj, root, path, depth, remaining_steps)?,
        Value::Object(map) => validate_object(map, obj, root, path, depth, remaining_steps)?,
        Value::Bool(_) | Value::Null => {}
    }

    validate_combinators(value, obj, root, path, depth, remaining_steps)?;
    validate_conditional(value, obj, root, path, depth, remaining_steps)?;

    Ok(())
}

fn validate_combinators(
    value: &Value,
    obj: &Map<String, Value>,
    root: &Value,
    path: &str,
    depth: usize,
    remaining_steps: &mut usize,
) -> Result<(), DecisionError> {
    if let Some(all_of) = obj.get("allOf").and_then(Value::as_array) {
        for sub in all_of {
            validate_node(value, sub, root, path, depth + 1, remaining_steps)?;
        }
    }

    if let Some(any_of) = obj.get("anyOf").and_then(Value::as_array) {
        let mut matched = false;

        for sub in any_of {
            match validate_node(value, sub, root, path, depth + 1, remaining_steps) {
                Ok(()) => {
                    matched = true;
                    break;
                }
                Err(err) if *remaining_steps == 0 => return Err(err),
                Err(_) => {}
            }
        }

        if !matched {
            return Err(schema_err(path, "value matched none of anyOf schemas"));
        }
    }

    if let Some(one_of) = obj.get("oneOf").and_then(Value::as_array) {
        let mut matches = 0usize;

        for sub in one_of {
            match validate_node(value, sub, root, path, depth + 1, remaining_steps) {
                Ok(()) => matches += 1,
                Err(err) if *remaining_steps == 0 => return Err(err),
                Err(_) => {}
            }
        }

        if matches != 1 {
            return Err(schema_err(
                path,
                format!("value matched {matches} oneOf schemas (expected 1)"),
            ));
        }
    }

    if let Some(not_schema) = obj.get("not") {
        match validate_node(value, not_schema, root, path, depth + 1, remaining_steps) {
            Ok(()) => {
                return Err(schema_err(path, "value matched disallowed 'not' schema"));
            }
            Err(err) if *remaining_steps == 0 => return Err(err),
            Err(_) => {}
        }
    }

    Ok(())
}

fn validate_conditional(
    value: &Value,
    obj: &Map<String, Value>,
    root: &Value,
    path: &str,
    depth: usize,
    remaining_steps: &mut usize,
) -> Result<(), DecisionError> {
    let Some(if_schema) = obj.get("if") else {
        return Ok(());
    };

    match validate_node(value, if_schema, root, path, depth + 1, remaining_steps) {
        Ok(()) => {
            if let Some(then_schema) = obj.get("then") {
                validate_node(value, then_schema, root, path, depth + 1, remaining_steps)?;
            }
        }
        Err(err) if *remaining_steps == 0 => return Err(err),
        Err(_) => {
            if let Some(else_schema) = obj.get("else") {
                validate_node(value, else_schema, root, path, depth + 1, remaining_steps)?;
            }
        }
    }

    Ok(())
}
