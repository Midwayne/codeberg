//! `PATCH /api/extensions` toggle handler updating per-project disabled lists atomically.
use super::{build_extensions_query, extension_write_lock, map_io_error};
use crate::web::runtime::http_util::{
    api_error, json_ok, map_local_view_error, read_json_body, require_json_mutation,
    DEFAULT_BODY_LIMIT,
};
use crate::web::runtime::hub::{ProjectContext, RuntimeHub};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::extensions::{list_extensions, ExtensionsListing, ExtensionsQuery};
use codeberg_d::local_views::{LocalViewError, DEFAULT_JSON_LIMIT};
use codeberg_d::platform::{self, Dir};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Copy)]
enum ToggleKind {
    Mcp,
    Skill,
}

impl ToggleKind {
    fn label(self) -> &'static str {
        match self {
            Self::Mcp => "MCP server",
            Self::Skill => "skill",
        }
    }

    fn disabled_file(self) -> &'static str {
        match self {
            Self::Mcp => "mcp-disabled.json",
            Self::Skill => "skills-disabled.json",
        }
    }
}

struct ToggleInput {
    kind: ToggleKind,
    name: String,
    enabled: bool,
}

enum ToggleError {
    BadRequest(String),
    LocalView(LocalViewError),
    Io(io::Error),
}

pub(super) async fn handle_toggle(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::PATCH, "extension changes") {
        return response;
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let input = match parse_toggle_input(&body) {
        Ok(parsed) => parsed,
        Err(message) => return text(StatusCode::BAD_REQUEST, &message),
    };

    let _guard = extension_write_lock().lock().await;
    let query = build_extensions_query(hub, ctx).await;
    let project_dir = ctx.project_dir.clone();

    let result =
        tokio::task::spawn_blocking(move || apply_toggle(&project_dir, &query, input)).await;

    match result {
        Ok(Ok(listing)) => json_ok(listing),
        Ok(Err(ToggleError::BadRequest(message))) => text(StatusCode::BAD_REQUEST, &message),
        Ok(Err(ToggleError::LocalView(err))) => map_local_view_error(err),
        Ok(Err(ToggleError::Io(err))) => map_io_error(err, "Could not update extension setting."),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "extensions_toggle_failed",
            "Could not update extension setting.",
        ),
    }
}

fn parse_toggle_input(body: &Value) -> Result<ToggleInput, String> {
    let Some(map) = body.as_object() else {
        return Err("Choose a MCP server by name and whether it is on.".to_owned());
    };

    let kind = match map.get("kind") {
        None | Some(Value::Null) => ToggleKind::Mcp,
        Some(Value::String(raw)) => match raw.as_str() {
            "mcp" => ToggleKind::Mcp,
            "skill" => ToggleKind::Skill,
            _ => return Err("Choose kind \"mcp\" or \"skill\".".to_owned()),
        },
        Some(_) => return Err("Choose kind \"mcp\" or \"skill\".".to_owned()),
    };

    let invalid = format!("Choose a {} by name and whether it is on.", kind.label());

    let Some(enabled) = map.get("enabled").and_then(Value::as_bool) else {
        return Err(invalid);
    };

    let Some(name) = map
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Err(invalid);
    };

    Ok(ToggleInput {
        kind,
        name: name.to_owned(),
        enabled,
    })
}

fn apply_toggle(
    project_dir: &Path,
    query: &ExtensionsQuery,
    input: ToggleInput,
) -> Result<ExtensionsListing, ToggleError> {
    let current = list_extensions(query, None).map_err(ToggleError::LocalView)?;

    let configured: HashSet<String> = match input.kind {
        ToggleKind::Mcp => {
            if !current.mcp_enabled {
                return Err(ToggleError::BadRequest(
                    "MCP servers are turned off with CODEBERG_MCP_USE=false.".to_owned(),
                ));
            }
            current.mcps.into_iter().map(|entry| entry.name).collect()
        }
        ToggleKind::Skill => current.skills.into_iter().map(|entry| entry.name).collect(),
    };

    if !configured.contains(&input.name) {
        return Err(ToggleError::BadRequest(format!(
            "No {} named {} is configured for this project.",
            input.kind.label(),
            input.name
        )));
    }

    let dir = platform::ensure_dir_nofollow(project_dir).map_err(ToggleError::Io)?;
    let file_name = input.kind.disabled_file();
    let mut disabled = read_disabled_strict(&dir, project_dir, file_name)?;

    if input.enabled {
        disabled.remove(&input.name);
    } else {
        disabled.insert(input.name);
    }

    let mut kept: Vec<String> = disabled
        .into_iter()
        .filter(|item| configured.contains(item))
        .collect();
    kept.sort();

    let mut bytes = serde_json::to_vec_pretty(&json!({ "disabled": kept }))
        .map_err(|err| ToggleError::Io(io::Error::other(err)))?;
    bytes.push(b'\n');

    platform::write_atomic(&dir, project_dir, file_name, &bytes).map_err(ToggleError::Io)?;

    list_extensions(query, None).map_err(ToggleError::LocalView)
}

fn read_disabled_strict(
    dir: &Dir,
    project_dir: &Path,
    file_name: &str,
) -> Result<HashSet<String>, ToggleError> {
    let Some(bytes) =
        platform::read_bounded_in(dir, file_name, DEFAULT_JSON_LIMIT).map_err(ToggleError::Io)?
    else {
        return Ok(HashSet::new());
    };

    let file_path = project_dir.join(file_name);
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|err| {
        ToggleError::BadRequest(format!(
            "{} is not valid; fix or delete it, then try again. ({err})",
            file_path.display()
        ))
    })?;

    let Some(items) = parsed
        .as_object()
        .and_then(|map| map.get("disabled"))
        .and_then(Value::as_array)
    else {
        return Err(ToggleError::BadRequest(format!(
            "{} is not valid; fix or delete it, then try again. (expected an object with a \"disabled\" array)",
            file_path.display()
        )));
    };

    Ok(items
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect())
}
