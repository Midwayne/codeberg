//! `POST /api/extensions` handler importing skills and delegating MCP server registration.
use super::mcp_write::write_mcp;
use super::{build_extensions_query, extension_write_lock, map_io_error};
use crate::web::runtime::http_util::{
    api_error, json_status, read_json_body, require_json_mutation, DEFAULT_BODY_LIMIT,
};
use crate::web::runtime::hub::{ProjectContext, RuntimeHub};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::extensions::parse_skill_document;
use codeberg_d::local_views::SKILL_FILE_LIMIT;
use codeberg_d::platform;
use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const INVALID_ADD_MSG: &str =
    "Choose a scope, kind and a name containing letters, numbers, dashes or underscores.";

enum AddPayload {
    Skill { content: String },
    Mcp { config: Value },
}

struct AddInput {
    root: PathBuf,
    name: String,
    payload: AddPayload,
}

pub(super) enum AddError {
    BadRequest(String),
    Io(io::Error),
}

pub(super) async fn handle_add(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "extension changes") {
        return response;
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let input = match parse_add_input(hub, ctx, &body) {
        Ok(parsed) => parsed,
        Err(message) => return text(StatusCode::BAD_REQUEST, &message),
    };

    let _guard = extension_write_lock().lock().await;
    let query = build_extensions_query(hub, ctx).await;

    let result = tokio::task::spawn_blocking(move || match input.payload {
        AddPayload::Skill { content } => write_skill(&input.root, &input.name, &content),
        AddPayload::Mcp { config } => write_mcp(&input.root, &input.name, config, &query),
    })
    .await;

    match result {
        Ok(Ok(())) => json_status(StatusCode::CREATED, json!({ "ok": true })),
        Ok(Err(AddError::BadRequest(message))) => text(StatusCode::BAD_REQUEST, &message),
        Ok(Err(AddError::Io(err))) => map_io_error(err, "Could not add extension."),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "extensions_add_failed",
            "Could not add extension.",
        ),
    }
}

fn parse_add_input(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    body: &Value,
) -> Result<AddInput, String> {
    let Some(map) = body.as_object() else {
        return Err(INVALID_ADD_MSG.to_owned());
    };

    let root = match map.get("scope").and_then(Value::as_str) {
        Some("project") => ctx.project_dir.clone(),
        Some("global" | "user") => hub.home.clone(),
        _ => return Err(INVALID_ADD_MSG.to_owned()),
    };

    let Some(name) = map.get("name").and_then(Value::as_str) else {
        return Err(INVALID_ADD_MSG.to_owned());
    };
    if !is_valid_extension_name(name) {
        return Err(INVALID_ADD_MSG.to_owned());
    }

    let payload = match map.get("kind").and_then(Value::as_str) {
        Some("skill") => {
            let Some(content) = map.get("content").and_then(Value::as_str) else {
                return Err("Provide a SKILL.md document up to 256 KB.".to_owned());
            };
            if content.len() as u64 > SKILL_FILE_LIMIT {
                return Err("Provide a SKILL.md document up to 256 KB.".to_owned());
            }
            AddPayload::Skill {
                content: content.to_owned(),
            }
        }
        Some("mcp") => AddPayload::Mcp {
            config: map.get("config").cloned().unwrap_or(Value::Null),
        },
        _ => return Err(INVALID_ADD_MSG.to_owned()),
    };

    Ok(AddInput {
        root,
        name: name.to_owned(),
        payload,
    })
}

fn write_skill(root: &Path, name: &str, content: &str) -> Result<(), AddError> {
    let Some(parsed) = parse_skill_document(content, name) else {
        return Err(AddError::BadRequest(
            "The skill document needs a description and its name must match.".to_owned(),
        ));
    };

    if parsed.name != name {
        return Err(AddError::BadRequest(
            "The skill document needs a description and its name must match.".to_owned(),
        ));
    }

    let root_dir = platform::ensure_dir_nofollow(root).map_err(AddError::Io)?;
    let skills_dir = platform::ensure_subdir_nofollow(&root_dir, "skills").map_err(AddError::Io)?;
    let skill_dir = platform::ensure_subdir_nofollow(&skills_dir, name).map_err(AddError::Io)?;

    if let Some(meta) =
        platform::entry_meta_nofollow(&skill_dir, "SKILL.md").map_err(AddError::Io)?
    {
        if meta.is_symlink {
            return Err(AddError::Io(platform::symlink_error("SKILL.md")));
        }

        return Err(AddError::BadRequest(
            "A skill with this name already exists in this scope.".to_owned(),
        ));
    }

    let skill_dir_path = root.join("skills").join(name);
    platform::write_atomic(&skill_dir, &skill_dir_path, "SKILL.md", content.as_bytes())
        .map_err(AddError::Io)?;

    Ok(())
}

fn is_valid_extension_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    platform::is_safe_segment(name)
        && (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}
