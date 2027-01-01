//! Project-isolated canvas settings and chat-scoped scene storage with revision checks.

mod lock;
mod normalize;
mod validate;

use super::io::{
    is_valid_session_id, open_dir_nofollow, read_json_in, CANVAS_JSON_LIMIT, DEFAULT_JSON_LIMIT,
};
use super::io_write::{now_iso8601, write_bytes_atomic};
use super::{LocalViewError, LocalViewResult};
use crate::platform;
use lock::{acquire_lock, compute_etag};
use normalize::{normalize_arrow_bindings, portable_app_state};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use validate::{validate_canvas_name, validate_scene};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct CanvasSettings {
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct CanvasSceneResponse {
    pub scene: Value,
    pub etag: String,
}

impl CanvasSceneResponse {
    pub fn etag_matches(&self, if_none_match: Option<&str>) -> bool {
        if_none_match.is_some_and(|tag| tag == self.etag)
    }
}

/// Manages one project's isolated `<project_data>/canvas` directory.
#[derive(Debug, Clone)]
pub struct CanvasService {
    root: PathBuf,
    default_enabled: bool,
}

impl CanvasService {
    pub fn new(root: PathBuf, default_enabled: bool) -> Self {
        Self {
            root,
            default_enabled,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Read `<root>/settings.json`; missing defaults to `default_enabled`, invalid yields 503.
    pub fn settings(&self) -> LocalViewResult<CanvasSettings> {
        let dir = match open_dir_nofollow(&self.root) {
            Ok(dir) => dir,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(CanvasSettings {
                    enabled: self.default_enabled,
                });
            }
            Err(error) => {
                return Err(LocalViewError::unavailable(format!(
                    "Cannot read canvas data: {error}"
                )));
            }
        };

        let value: Option<Value> = read_json_in(&dir, "settings.json", DEFAULT_JSON_LIMIT)?;
        let Some(value) = value else {
            return Ok(CanvasSettings {
                enabled: self.default_enabled,
            });
        };

        let enabled = value
            .as_object()
            .and_then(|map| map.get("enabled"))
            .and_then(Value::as_bool)
            .ok_or_else(|| LocalViewError::unavailable("Invalid canvas settings."))?;

        Ok(CanvasSettings { enabled })
    }

    /// Atomically update `<root>/settings.json` under the project's cross-process canvas lock.
    pub fn configure(&self, enabled: bool) -> LocalViewResult<CanvasSettings> {
        self.with_lock(|| {
            let bytes = serde_json::to_vec(&CanvasSettings { enabled })
                .map_err(|error| LocalViewError::unavailable(error.to_string()))?;

            write_bytes_atomic(&self.root, "settings.json", &bytes).map_err(|error| {
                LocalViewError::unavailable(format!("Cannot save canvas settings: {error}"))
            })?;

            Ok(CanvasSettings { enabled })
        })
    }

    pub fn require_enabled(&self) -> LocalViewResult<()> {
        if !self.settings()?.enabled {
            return Err(LocalViewError::forbidden(
                "Canvas is disabled. Enable it in Settings → Canvas.",
            ));
        }

        Ok(())
    }

    /// Create an empty chat-scoped scene (`chat-<chat_id>`) if absent, or return the existing one.
    pub fn create_chat_scene(&self, chat_id: &str) -> LocalViewResult<Value> {
        let name = scoped_chat_name(chat_id)?;
        validate_canvas_name(&name)?;

        self.with_lock(|| {
            self.require_enabled()?;

            if let Ok(existing) = self.read_scene_by_name(&name) {
                return Ok(existing);
            }

            let scene = json!({
                "type": "excalidraw",
                "version": 2,
                "source": "codeberg",
                "name": name,
                "elements": [],
                "appState": { "viewBackgroundColor": "#ffffff" },
                "files": {},
                "revision": 0,
                "updatedAt": now_iso8601(),
            });

            self.write_scene(&name, &scene)?;
            Ok(scene)
        })
    }

    /// Read a chat's saved scene and compute its opaque SHA-256 ETag.
    pub fn get_scene(&self, chat_id: &str) -> LocalViewResult<CanvasSceneResponse> {
        self.require_enabled()?;
        let name = scoped_chat_name(chat_id)?;
        let scene = self.read_scene_by_name(&name)?;
        let etag = compute_etag(&self.root, &scene);

        Ok(CanvasSceneResponse { scene, etag })
    }

    /// Atomically persist a browser edit with optimistic revision checking and arrow normalization.
    pub fn save_browser_scene(&self, chat_id: &str, mut incoming: Value) -> LocalViewResult<Value> {
        self.require_enabled()?;
        let expected_name = scoped_chat_name(chat_id)?;
        validate_scene(&incoming)?;

        self.with_lock(|| {
            let current = self.read_scene_by_name(&expected_name)?;
            let current_name = current["name"].as_str().unwrap_or("");
            let incoming_name = incoming["name"].as_str().unwrap_or("");

            if incoming_name != current_name {
                return Err(LocalViewError::conflict(
                    "Active canvas changed. Reconnect before saving.",
                ));
            }

            let current_rev = current["revision"].as_u64().unwrap_or(0);
            let incoming_rev = incoming["revision"].as_u64().unwrap_or(0);
            if incoming_rev != current_rev {
                return Err(LocalViewError::conflict(format!(
                    "Canvas revision conflict: expected {incoming_rev}, current {current_rev}. Read canvas_get and retry."
                )));
            }

            if let Some(app_state) = incoming.get("appState").and_then(Value::as_object) {
                incoming["appState"] = Value::Object(portable_app_state(app_state));
            }

            if let Some(elements) = incoming.get_mut("elements").and_then(Value::as_array_mut) {
                normalize_arrow_bindings(elements);
            }

            incoming["revision"] = Value::from(current_rev.saturating_add(1));
            incoming["updatedAt"] = Value::String(now_iso8601());

            validate_scene(&incoming)?;
            self.write_scene(current_name, &incoming)?;

            Ok(incoming)
        })
    }

    /// Copy `parent_id`'s scene into `chat_id` once when a conversation branches.
    pub fn fork_chat_scene(&self, chat_id: &str, parent_id: &str) -> LocalViewResult<()> {
        let target_name = scoped_chat_name(chat_id)?;
        let parent_name = scoped_chat_name(parent_id)?;

        self.with_lock(|| {
            if self.read_scene_by_name(&target_name).is_ok() {
                return Ok(());
            }

            let mut parent = match self.read_scene_by_name(&parent_name) {
                Ok(scene) => scene,
                Err(err) if err.status == axum::http::StatusCode::NOT_FOUND => return Ok(()),
                Err(err) => return Err(err),
            };

            if let Some(obj) = parent.as_object_mut() {
                obj.insert("name".to_owned(), Value::String(target_name.clone()));
                obj.insert("revision".to_owned(), Value::from(0));
                obj.insert("updatedAt".to_owned(), Value::String(now_iso8601()));
            }

            validate_scene(&parent)?;
            self.write_scene(&target_name, &parent)
        })
    }

    fn read_scene_by_name(&self, name: &str) -> LocalViewResult<Value> {
        validate_canvas_name(name)?;

        let dir = match open_dir_nofollow(&self.root) {
            Ok(dir) => dir,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(LocalViewError::not_found("Canvas not found."));
            }
            Err(error) => {
                return Err(LocalViewError::unavailable(format!(
                    "Cannot read canvas data: {error}"
                )));
            }
        };

        let filename = format!("{name}.excalidraw");
        let Some(scene): Option<Value> = read_json_in(&dir, &filename, CANVAS_JSON_LIMIT)? else {
            return Err(LocalViewError::not_found("Canvas not found."));
        };

        validate_scene(&scene)?;
        if scene["name"].as_str() != Some(name) {
            return Err(LocalViewError::unavailable(
                "Canvas filename and scene name disagree.",
            ));
        }

        Ok(scene)
    }

    fn write_scene(&self, name: &str, scene: &Value) -> LocalViewResult<()> {
        let bytes = serde_json::to_vec(scene)
            .map_err(|error| LocalViewError::unavailable(error.to_string()))?;

        write_bytes_atomic(&self.root, &format!("{name}.excalidraw"), &bytes)
            .map_err(|error| LocalViewError::unavailable(format!("Cannot save canvas: {error}")))
    }

    fn with_lock<T>(&self, action: impl FnOnce() -> LocalViewResult<T>) -> LocalViewResult<T> {
        platform::create_dir_private(&self.root).map_err(|error| {
            LocalViewError::unavailable(format!("Cannot prepare canvas: {error}"))
        })?;

        let _guard = acquire_lock(&self.root.join(".write-lock"))?;
        action()
    }
}

fn scoped_chat_name(chat_id: &str) -> LocalViewResult<String> {
    if !is_valid_session_id(chat_id) {
        return Err(LocalViewError::bad_request(
            "A valid chat ID is required for this canvas.",
        ));
    }

    Ok(format!("chat-{chat_id}"))
}
