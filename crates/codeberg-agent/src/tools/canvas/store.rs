//! `CanvasStore` managing persistent Excalidraw v2 scenes compatible with `local_views/canvas`.

use super::error::{CanvasError, CanvasResult};
use super::groups::is_deleted;
use super::mutations::mutate;
use super::storage::{
    compute_etag, now_iso8601, read_json_bounded, with_canvas_lock, write_json_atomic,
    DEFAULT_JSON_LIMIT,
};
use super::store_io::{
    check_revision, commit_scene, read_scene_if_exists, read_settings, scope_name, write_settings,
};
use super::store_view::{build_description, build_summary};
use super::types::{is_valid_session_id, valid_canvas_name, CanvasSettings, Mutation, Scene};
use super::validation::{normalize_arrow_bindings, portable_app_state, validate_scene_value};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Manages one project's isolated `<project_data>/canvas` directory.
#[derive(Debug, Clone)]
pub struct CanvasStore {
    root: PathBuf,
    url: String,
    default_enabled: bool,
    chat_id: Option<String>,
}

impl CanvasStore {
    pub fn new(root: PathBuf, url: impl Into<String>, default_enabled: bool) -> Self {
        Self {
            root,
            url: url.into(),
            default_enabled,
            chat_id: None,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn chat_id(&self) -> Option<&str> {
        self.chat_id.as_deref()
    }

    pub fn for_chat(&self, chat_id: &str) -> CanvasResult<Self> {
        if !is_valid_session_id(chat_id) {
            return Err(CanvasError::InvalidRequest(
                "A valid chat ID is required for this canvas.".to_owned(),
            ));
        }

        let sep = if self.url.contains('?') { '&' } else { '?' };
        let scoped_url = format!("{}{sep}chat={chat_id}", self.url);

        Ok(Self {
            root: self.root.clone(),
            url: scoped_url,
            default_enabled: self.default_enabled,
            chat_id: Some(chat_id.to_owned()),
        })
    }

    pub fn ensure(&self) -> CanvasResult<Scene> {
        let Some(chat_id) = &self.chat_id else {
            return Err(CanvasError::InvalidRequest(
                "A chat is required.".to_owned(),
            ));
        };

        self.create(&format!("chat-{chat_id}"))
    }

    pub fn settings(&self) -> CanvasResult<CanvasSettings> {
        read_settings(&self.root, self.default_enabled)
    }

    pub fn configure(&self, enabled: bool) -> CanvasResult<CanvasSettings> {
        write_settings(&self.root, enabled)
    }

    pub fn available(&self) -> bool {
        self.settings().map(|s| s.enabled).unwrap_or(false)
    }

    pub fn require_enabled(&self) -> CanvasResult<()> {
        if !self.settings()?.enabled {
            return Err(CanvasError::Forbidden(
                "Canvas is disabled. Enable it in Settings → Canvas.".to_owned(),
            ));
        }

        Ok(())
    }

    pub fn create(&self, name: &str) -> CanvasResult<Scene> {
        let scoped = scope_name(self.chat_id.as_deref(), Some(name))?.unwrap_or_default();
        valid_canvas_name(&scoped)?;

        with_canvas_lock(&self.root, || {
            self.require_enabled()?;

            if let Some(existing) = read_scene_if_exists(&self.root, &scoped)? {
                return if self.chat_id.is_some() {
                    Ok(existing)
                } else {
                    Err(CanvasError::InvalidRequest(
                        "Canvas already exists. Use canvas_open.".to_owned(),
                    ))
                };
            }

            let scene = Scene::empty(&scoped, now_iso8601());
            write_json_atomic(&self.root, &format!("{scoped}.excalidraw"), &scene)?;

            if self.chat_id.is_none() {
                write_json_atomic(&self.root, "index.json", &json!({ "active": scoped }))?;
            }

            Ok(scene)
        })
    }

    pub fn open(&self, name: &str) -> CanvasResult<Scene> {
        valid_canvas_name(name)?;

        with_canvas_lock(&self.root, || {
            let scene = self.current(Some(name))?;

            if self.chat_id.is_none() {
                write_json_atomic(&self.root, "index.json", &json!({ "active": name }))?;
            }

            Ok(scene)
        })
    }

    pub fn current(&self, name: Option<&str>) -> CanvasResult<Scene> {
        self.require_enabled()?;
        let resolved = match scope_name(self.chat_id.as_deref(), name)? {
            Some(n) => n,
            None => {
                let index: Option<Value> =
                    read_json_bounded(&self.root, "index.json", DEFAULT_JSON_LIMIT)?;
                index
                    .and_then(|v| v.get("active").and_then(Value::as_str).map(str::to_owned))
                    .ok_or_else(|| {
                        CanvasError::NotFound("No active canvas. Create or open one.".to_owned())
                    })?
            }
        };

        valid_canvas_name(&resolved)?;
        read_scene_if_exists(&self.root, &resolved)?
            .ok_or_else(|| CanvasError::NotFound("Canvas not found.".to_owned()))
    }

    pub fn list(&self) -> CanvasResult<Vec<Value>> {
        self.require_enabled()?;
        let entries = match fs::read_dir(&self.root) {
            Ok(iter) => iter,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => {
                return Err(CanvasError::Unavailable(format!(
                    "Cannot list canvases: {err}"
                )));
            }
        };

        let scoped_stem = self.chat_id.as_deref().map(|id| format!("chat-{id}"));
        let mut stems: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter_map(|name| name.strip_suffix(".excalidraw").map(str::to_owned))
            .filter(|stem| {
                scoped_stem
                    .as_deref()
                    .is_none_or(|expected| stem == expected)
            })
            .collect();
        stems.sort();

        stems
            .into_iter()
            .map(|stem| {
                let scene = self.current(Some(&stem))?;
                let count = scene.elements.iter().filter(|el| !is_deleted(el)).count();
                Ok(json!({ "name": scene.name, "updatedAt": scene.updated_at, "elementCount": count }))
            })
            .collect()
    }

    pub fn change(&self, operation: &str, input: &Mutation) -> CanvasResult<Scene> {
        with_canvas_lock(&self.root, || {
            let mut scene = self.current(input.name.as_deref())?;
            check_revision(&scene, input.revision)?;
            mutate(&mut scene, operation, input)?;
            commit_scene(&self.root, &mut scene)
        })
    }

    pub fn save_browser(&self, value: &Value) -> CanvasResult<Scene> {
        validate_scene_value(value)?;
        let mut next: Scene = serde_json::from_value(value.clone())
            .map_err(|err| CanvasError::InvalidRequest(format!("Malformed canvas scene: {err}")))?;

        with_canvas_lock(&self.root, || {
            let current = self.current(None)?;

            if next.name != current.name {
                return Err(CanvasError::Conflict(
                    "Active canvas changed. Reconnect before saving.".to_owned(),
                ));
            }

            check_revision(&current, Some(next.revision))?;
            next.app_state = portable_app_state(&next.app_state);
            normalize_arrow_bindings(&mut next.elements);
            commit_scene(&self.root, &mut next)
        })
    }

    pub fn etag(&self, scene: &Scene) -> String {
        compute_etag(&self.root, scene)
    }

    pub fn describe(&self, scene: &Scene, offset: usize, limit: usize) -> Value {
        build_description(
            &self.root,
            &self.url,
            self.chat_id.as_deref(),
            scene,
            offset,
            limit,
        )
    }

    pub fn summary(&self, scene: &Scene) -> Value {
        build_summary(&self.root, &self.url, self.chat_id.as_deref(), scene)
    }
}
