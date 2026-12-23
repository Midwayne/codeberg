use super::discovery::discover;
use super::{Manager, Project};
use crate::api::{string, Error, Result, FORBIDDEN, INVALID, MISSING};
use crate::index;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::{fs, io};

impl Manager {
    fn add(&mut self, body: &Value) -> Result<Response> {
        let raw = string(body, "root");
        if !Path::new(raw).is_absolute() || raw.contains(['\r', '\n', '\t', '\0']) {
            return Err(INVALID);
        }
        let dir = fs::canonicalize(raw).map_err(|_| INVALID)?;
        if !dir.is_dir() {
            return Err(INVALID);
        }
        let path = dir.to_str().ok_or(INVALID)?;
        let id = format!("p-{:.16}", format!("{:x}", Sha256::digest(path.as_bytes())));
        if let Some(existing) = self.data.projects.iter().find(|p| p.id == id) {
            return Ok((
                StatusCode::CONFLICT,
                Json(json!({"message":"project already exists","project":existing})),
            )
                .into_response());
        }

        let roots = discover(&dir);
        let mut name = string(body, "name").trim().to_owned();
        if name.is_empty() {
            name = roots[0].key.clone()
        }
        if name.chars().count() > 120 {
            return Err(INVALID);
        }
        let mut data = self.data.clone();
        let mut extra = HashMap::new();
        if let Some(i) = data.removed.iter().position(|r| r["id"] == id) {
            let previous = data.removed.remove(i);
            if let Some(legacy) = previous.get("legacyIndex") {
                extra.insert("legacyIndex".into(), legacy.clone());
            }
        }
        if data.default_id.is_empty() {
            data.default_id = id.clone()
        }
        let project = Project {
            id,
            name,
            roots,
            directory: Some(dir),
            extra,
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
        let mut data = self.data.clone();
        let i = data
            .projects
            .iter()
            .position(|p| p.id == id)
            .ok_or(MISSING)?;
        match (method, parts.next()) {
            (Method::POST, Some("retry")) => {
                self.active.remove(id);
                Ok(Json(json!({"ok":true})).into_response())
            }
            (Method::PATCH, None) => {
                let name = string(&body, "name").trim();
                if name.is_empty() || name.chars().count() > 120 {
                    return Err(INVALID);
                }
                data.projects[i].name = name.into();
                self.save(data)?;
                Ok(Json(&self.data.projects[i]).into_response())
            }
            (Method::DELETE, None) => {
                let mode = string(&body, "mode");
                if !matches!(mode, "all" | "index") {
                    return Err(INVALID);
                }
                let project = data.projects.remove(i);
                let dir = self.home.join("projects").join(id);
                if self.home.join("projects").is_symlink()
                    || dir.is_symlink()
                    || project.roots.iter().any(|r| r.root.starts_with(&dir))
                {
                    return Err(FORBIDDEN);
                }
                let mut removed = json!({"id":id});
                if let Some(legacy) = project.extra.get("legacyIndex") {
                    removed["legacyIndex"] = legacy.clone();
                }
                data.removed.push(removed);
                if data.default_id == id {
                    data.default_id = data
                        .projects
                        .first()
                        .map(|p| p.id.clone())
                        .unwrap_or_default();
                }
                if self
                    .active
                    .get(id)
                    .is_some_and(|runtime| Arc::strong_count(runtime) > 1)
                {
                    return Err(Error(409, "PROJECT_BUSY"));
                }
                let previous = self.data.clone();
                self.save(data)?;
                self.active.remove(id);
                let result = (|| -> io::Result<()> {
                    index::clear_remote(&project.roots)?;
                    if self.startup_id.as_deref() == Some(id) {
                        if let Some(base) = self.worker.as_ref().and_then(|w| w.cache.as_ref()) {
                            let mut path = base.as_os_str().to_owned();
                            path.push(".rust-v1");
                            if Path::new(&path).is_file() {
                                fs::remove_file(path)?;
                            }
                        }
                    }
                    clear_local(&dir, mode)
                })();
                if let Err(error) = result {
                    self.save(previous)?;
                    return Err(error.into());
                }
                Ok(Json(self.view()).into_response())
            }
            _ => Err(Error(405, "METHOD_NOT_ALLOWED")),
        }
    }
}

fn clear_local(dir: &Path, mode: &str) -> io::Result<()> {
    let remove = |path: &Path| match fs::remove_dir_all(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    };
    if mode == "all" {
        return remove(dir);
    }
    remove(&dir.join("index"))?;
    match fs::remove_file(dir.join("rust-index.rust-v1")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
