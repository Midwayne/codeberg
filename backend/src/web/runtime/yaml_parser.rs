//! Indentation-driven `models.yml` subset parser producing normalized model entries.
use super::models_yaml::CatalogError;
use serde_json::{json, Map, Value};

const VALID_EFFORTS: [&str; 6] = [
    "provider-default",
    "none",
    "minimal",
    "low",
    "medium",
    "high",
];
const VALID_INPUTS: [&str; 4] = ["text", "vision", "audio", "video"];

struct ParserState {
    models: Vec<Value>,
    decisions: Vec<Value>,
    in_providers: bool,
    provider: Option<String>,
    section: Option<&'static str>,
    item_id: Option<String>,
    fields: Map<String, Value>,
    list_field: Option<String>,
}

impl ParserState {
    fn new() -> Self {
        Self {
            models: Vec::new(),
            decisions: Vec::new(),
            in_providers: false,
            provider: None,
            section: None,
            item_id: None,
            fields: Map::new(),
            list_field: None,
        }
    }

    fn flush(&mut self) -> Result<(), CatalogError> {
        let Some(id) = self.item_id.take() else {
            return Ok(());
        };
        let prov = self.provider.as_deref().unwrap_or_default();
        let taken = std::mem::take(&mut self.fields);

        match self.section {
            Some("models") => self.models.push(build_model_entry(prov, &id, &taken)?),
            Some("decision_models") => self
                .decisions
                .push(build_decision_entry(prov, &id, &taken)?),
            _ => {}
        }

        Ok(())
    }
}

pub(super) fn parse_models_yaml(bytes: &[u8]) -> Result<(Vec<Value>, Vec<Value>), CatalogError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| CatalogError::InvalidConfig("models.yml must be valid UTF-8".into()))?;
    let mut state = ParserState::new();

    for raw_line in text.lines() {
        let trimmed = strip_yaml_comment(raw_line).trim();
        if trimmed.is_empty() {
            continue;
        }

        let indent = raw_line.bytes().take_while(|&b| b == b' ').count();

        if indent == 0 {
            state.flush()?;
            state.provider = None;
            state.section = None;
            state.list_field = None;
            state.in_providers = trimmed == "providers:";
            continue;
        }

        if !state.in_providers {
            continue;
        }

        if indent == 2 && trimmed.ends_with(':') {
            state.flush()?;
            state.provider = Some(unquote(trimmed.trim_end_matches(':')));
            state.section = None;
            state.list_field = None;
            continue;
        }

        if indent == 4 && trimmed.ends_with(':') {
            state.flush()?;
            state.section = match unquote(trimmed.trim_end_matches(':')).as_str() {
                "models" => Some("models"),
                "decision_models" => Some("decision_models"),
                _ => None,
            };
            state.list_field = None;
            continue;
        }

        if indent == 6 && trimmed.ends_with(':') && state.section.is_some() {
            state.flush()?;
            state.item_id = Some(unquote(trimmed.trim_end_matches(':')));
            state.list_field = None;
            continue;
        }

        if indent >= 8 && state.item_id.is_some() {
            parse_item_line(&mut state, trimmed);
        }
    }

    state.flush()?;

    if state.models.is_empty() {
        return Err(CatalogError::InvalidConfig(
            "models.yml must define at least one model".into(),
        ));
    }

    Ok((state.models, state.decisions))
}

fn parse_item_line(state: &mut ParserState, trimmed: &str) {
    if let Some(rest) = trimmed.strip_prefix("- ") {
        if let Some(field) = &state.list_field {
            let entry = state
                .fields
                .entry(field.clone())
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Some(arr) = entry.as_array_mut() {
                arr.push(Value::String(unquote(rest.trim())));
            }
        }
        return;
    }

    if let Some((key, val)) = trimmed.split_once(':') {
        let key = unquote(key.trim());
        let val = val.trim();
        if val.is_empty() {
            state.list_field = Some(key);
        } else {
            state.list_field = None;
            state.fields.insert(key, parse_yaml_scalar(val));
        }
    }
}

fn build_model_entry(
    provider: &str,
    id: &str,
    fields: &Map<String, Value>,
) -> Result<Value, CatalogError> {
    let model_id = fields.get("model").and_then(Value::as_str).unwrap_or(id);
    let label = fields.get("label").and_then(Value::as_str).unwrap_or(id);
    let context_window = fields
        .get("context_window")
        .and_then(Value::as_u64)
        .filter(|&w| w >= 1024)
        .ok_or_else(|| {
            CatalogError::InvalidConfig(format!("invalid context_window for {provider}:{id}"))
        })?;

    let efforts: Vec<String> = fields
        .get("efforts")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|item| VALID_EFFORTS.contains(item) || *item == "max")
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    if efforts.is_empty() {
        return Err(CatalogError::InvalidConfig(format!(
            "invalid efforts for {provider}:{id}"
        )));
    }

    let inputs: Vec<String> = fields
        .get("inputs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|item| VALID_INPUTS.contains(item) || *item == "pdf")
                .map(str::to_owned)
                .collect()
        })
        .filter(|items: &Vec<String>| !items.is_empty())
        .unwrap_or_else(|| vec!["text".to_owned()]);

    Ok(json!({
        "key": format!("{provider}:{id}"),
        "model": format!("{provider}:{model_id}"),
        "provider": provider,
        "label": label,
        "contextWindow": context_window,
        "efforts": efforts,
        "inputs": inputs,
    }))
}

fn build_decision_entry(
    provider: &str,
    id: &str,
    fields: &Map<String, Value>,
) -> Result<Value, CatalogError> {
    let model_id = fields.get("model").and_then(Value::as_str).unwrap_or(id);
    let label = fields.get("label").and_then(Value::as_str).unwrap_or(id);

    Ok(json!({
        "key": format!("{provider}:{id}"),
        "model": format!("{provider}:{model_id}"),
        "provider": provider,
        "label": label,
    }))
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;

    for (idx, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => return &line[..idx],
            _ => {}
        }
    }

    line
}

fn parse_yaml_scalar(raw: &str) -> Value {
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let items = inner
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(|item| Value::String(unquote(item)))
            .collect();
        return Value::Array(items);
    }

    let cleaned = unquote(raw);
    if let Ok(number) = cleaned.parse::<u64>() {
        return Value::from(number);
    }

    match cleaned.as_str() {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => Value::String(cleaned),
    }
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }

    trimmed.to_owned()
}
