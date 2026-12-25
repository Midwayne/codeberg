use super::{discovery::discover, project_id, Catalog, Manager, Project};
use crate::api::{string, Error, Result, INVALID, MISSING};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

fn directory(raw: &str) -> Result<PathBuf> {
    if !Path::new(raw).is_absolute() || raw.contains(['\r', '\n', '\t', '\0']) {
        return Err(INVALID);
    }

    let dir = fs::canonicalize(raw).map_err(|_| INVALID)?;
    if !dir.is_dir() {
        return Err(INVALID);
    }

    Ok(dir)
}

fn project_name(body: &Value, fallback: &str) -> Result<String> {
    let name = string(body, "name").trim();
    let name = if name.is_empty() { fallback } else { name };

    if name.is_empty() || name.chars().count() > 120 {
        return Err(INVALID);
    }

    Ok(name.to_owned())
}

impl Catalog {
    fn restore_metadata(&mut self, id: &str) -> HashMap<String, Value> {
        let mut extra = HashMap::new();

        if let Some(position) = self.removed.iter().position(|entry| entry["id"] == id) {
            let previous = self.removed.remove(position);

            if let Some(legacy) = previous.get("legacyIndex") {
                extra.insert("legacyIndex".into(), legacy.clone());
            }
        }

        extra
    }
}

impl Manager {
    fn add(&mut self, body: &Value) -> Result<Response> {
        let dir = directory(string(body, "root"))?;
        let id = project_id(dir.to_str().ok_or(INVALID)?);

        if let Some(existing) = self.data.projects.iter().find(|project| project.id == id) {
            let conflict = json!({
                "message": "project already exists",
                "project": existing,
            });

            return Ok((StatusCode::CONFLICT, Json(conflict)).into_response());
        }

        let roots = discover(&dir);
        let name = project_name(body, &roots[0].key)?;
        let mut data = self.data.clone();

        if data.default_id.is_empty() {
            data.default_id = id.clone();
        }

        let project = Project {
            extra: data.restore_metadata(&id),
            id,
            name,
            roots,
            directory: Some(dir),
        };

        data.projects.push(project.clone());
        self.save(data)?;

        Ok((StatusCode::CREATED, Json(project)).into_response())
    }

    pub(super) fn mutate(&mut self, method: Method, path: &str, body: Value) -> Result<Response> {
        if path == "/projects" && method == Method::POST {
            return self.add(&body);
        }

        let mut parts = path.trim_start_matches("/projects/").split('/');
        let id = parts.next().ok_or(MISSING)?;
        let position = self
            .data
            .projects
            .iter()
            .position(|project| project.id == id)
            .ok_or(MISSING)?;

        match (method, parts.next()) {
            (Method::POST, Some("retry")) => {
                self.active.remove(id);
                Ok(Json(json!({ "ok": true })).into_response())
            }
            (Method::PATCH, None) => {
                let mut data = self.data.clone();
                data.projects[position].name = project_name(&body, "")?;
                self.save(data)?;

                Ok(Json(&self.data.projects[position]).into_response())
            }
            (Method::DELETE, None) => self.delete(position, string(&body, "mode")),
            _ => Err(Error(405, "METHOD_NOT_ALLOWED")),
        }
    }
}
