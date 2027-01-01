//! Model settings write validation and atomic persistence for `PUT /api/models`.
use super::config::StandaloneEnv;
use super::http_util::{api_error, json_ok, read_json_body, require_json_mutation};
use super::hub::RuntimeHub;
use super::models_yaml::{load_catalog, CatalogError};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::settings_file::{read, Destination, LIMIT};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;

pub(crate) async fn put_models(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::PUT, "model settings") {
        return response;
    }

    let body = match read_json_body(request, LIMIT as usize).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let _write_lock = hub.model_write_gate.lock().await;
    let home = hub.home.clone();
    let env = hub.env.clone();

    let result = tokio::task::spawn_blocking(move || commit_models(&home, &env, &body)).await;

    match result {
        Ok(Ok(resolved)) => json_ok(resolved),
        Ok(Err((status, msg))) => text(status, &msg),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "models_save_failed",
            "Could not save model settings.",
        ),
    }
}

pub(crate) fn validate_choice(
    raw: &Value,
    models: &[Value],
) -> Result<Value, (StatusCode, String)> {
    let Some(obj) = raw.as_object() else {
        return Err((
            StatusCode::BAD_REQUEST,
            "unknown or unavailable model".to_owned(),
        ));
    };

    let Some(key) = obj.get("key").and_then(Value::as_str) else {
        return Err((
            StatusCode::BAD_REQUEST,
            "unknown or unavailable model".to_owned(),
        ));
    };

    let Some(item) = models.iter().find(|entry| entry["key"] == key) else {
        return Err((
            StatusCode::BAD_REQUEST,
            "unknown or unavailable model".to_owned(),
        ));
    };

    let effort = obj.get("effort").and_then(Value::as_str).unwrap_or("");
    let supported = item["efforts"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|val| val == effort));

    if !supported {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("unsupported effort for {key}"),
        ));
    }

    Ok(json!({ "key": key, "effort": effort }))
}

fn commit_models(
    home: &Path,
    env: &StandaloneEnv,
    body: &Value,
) -> Result<Value, (StatusCode, String)> {
    let Some(values) = body.as_object() else {
        return Err((
            StatusCode::BAD_REQUEST,
            "settings must have chat and learning selections".to_owned(),
        ));
    };

    let loaded = load_catalog(home, env).map_err(|err| match err {
        CatalogError::NoAvailableProviders { .. } => (
            StatusCode::SERVICE_UNAVAILABLE,
            "models.yml contains no providers available with the current credentials".to_owned(),
        ),
        CatalogError::InvalidConfig(msg) => (StatusCode::BAD_REQUEST, msg),
    })?;

    let chat = validate_choice(values.get("chat").unwrap_or(&Value::Null), &loaded.models)?;
    let learning = validate_choice(
        values.get("learning").unwrap_or(&Value::Null),
        &loaded.models,
    )?;

    let summary = match values.get("summary") {
        None => None,
        Some(Value::Null) => Some(Value::Null),
        Some(val) => Some(validate_choice(val, &loaded.models)?),
    };

    let judge = match values.get("judge") {
        None => None,
        Some(val) => Some(validate_switched(val, &loaded.models, "judge")?),
    };

    let subagents = match values.get("subagents") {
        None => None,
        Some(val) => Some(validate_switched(val, &loaded.models, "subagents")?),
    };

    let decisions = match values.get("decisions") {
        None => None,
        Some(Value::Null) => Some(Value::Null),
        Some(Value::String(key))
            if loaded
                .decision_models
                .iter()
                .any(|item| item["key"] == *key) =>
        {
            Some(Value::String(key.clone()))
        }
        Some(_) => {
            return Err((
                StatusCode::BAD_REQUEST,
                "unknown or unavailable decision model".to_owned(),
            ));
        }
    };

    let prior_bytes = read(&home.join("model-settings.json")).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not read model-settings.json.".to_owned(),
        )
    })?;

    let mut document = match &prior_bytes {
        Some(bytes) => serde_json::from_slice::<Value>(bytes)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    "Invalid model-settings.json. Repair the JSON or restore a backup.".to_owned(),
                )
            })?,
        None => Map::new(),
    };

    document.insert("chat".into(), chat);
    document.insert("learning".into(), learning);
    if let Some(val) = summary {
        document.insert("summary".into(), val);
    }
    if let Some(val) = judge {
        document.insert("judge".into(), val);
    }
    if let Some(val) = subagents {
        document.insert("subagents".into(), val);
    }
    if let Some(val) = decisions {
        document.insert("decisions".into(), val);
    }

    let next_value = Value::Object(document);
    let encoded = serde_json::to_vec_pretty(&next_value)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;

    let expected_hash = prior_bytes
        .as_ref()
        .map(|bytes| format!("{:x}", Sha256::digest(bytes)));

    let published = Destination::Models
        .publish_if(home, &encoded, |current| match (&expected_hash, current) {
            (Some(hash), Some(bytes)) => format!("{:x}", Sha256::digest(bytes)) == *hash,
            (None, None) => true,
            _ => false,
        })
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;

    if !published {
        return Err((
            StatusCode::CONFLICT,
            "Reload model settings before saving.".to_owned(),
        ));
    }

    Ok(loaded.catalog.resolve(&next_value))
}

fn validate_switched(
    raw: &Value,
    models: &[Value],
    role: &str,
) -> Result<Value, (StatusCode, String)> {
    let Some(obj) = raw.as_object() else {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("{role} needs an enabled switch"),
        ));
    };

    let Some(enabled) = obj.get("enabled").and_then(Value::as_bool) else {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("{role} needs an enabled switch"),
        ));
    };

    let model = match obj.get("model") {
        None | Some(Value::Null) => Value::Null,
        Some(val) => validate_choice(val, models)?,
    };

    Ok(json!({ "enabled": enabled, "model": model }))
}
