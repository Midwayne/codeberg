//! Disk I/O, scoping, and settings helpers backing `CanvasStore`.

use super::error::{CanvasError, CanvasResult};
use super::storage::{
    now_iso8601, read_json_bounded, with_canvas_lock, write_json_atomic, DEFAULT_JSON_LIMIT,
};
use super::types::{CanvasSettings, Scene};
use super::validation::{validate_scene, validate_scene_value, CANVAS_JSON_LIMIT};
use serde_json::Value;
use std::path::Path;

pub(super) fn read_settings(root: &Path, default_enabled: bool) -> CanvasResult<CanvasSettings> {
    let value: Option<Value> = read_json_bounded(root, "settings.json", DEFAULT_JSON_LIMIT)?;

    let Some(value) = value else {
        return Ok(CanvasSettings {
            enabled: default_enabled,
        });
    };

    let enabled = value
        .as_object()
        .and_then(|map| map.get("enabled"))
        .and_then(Value::as_bool)
        .ok_or_else(|| CanvasError::Unavailable("Invalid canvas settings.".to_owned()))?;

    Ok(CanvasSettings { enabled })
}

pub(super) fn write_settings(root: &Path, enabled: bool) -> CanvasResult<CanvasSettings> {
    with_canvas_lock(root, || {
        let settings = CanvasSettings { enabled };
        write_json_atomic(root, "settings.json", &settings)?;
        Ok(settings)
    })
}

pub(super) fn read_scene_if_exists(root: &Path, name: &str) -> CanvasResult<Option<Scene>> {
    let filename = format!("{name}.excalidraw");
    let Some(raw): Option<Value> = read_json_bounded(root, &filename, CANVAS_JSON_LIMIT)? else {
        return Ok(None);
    };

    validate_scene_value(&raw)?;
    let scene: Scene = serde_json::from_value(raw)
        .map_err(|err| CanvasError::Unavailable(format!("Invalid canvas scene: {err}")))?;

    if scene.name != name {
        return Err(CanvasError::Unavailable(
            "Canvas filename and scene name disagree.".to_owned(),
        ));
    }

    Ok(Some(scene))
}

pub(super) fn scope_name(
    chat_id: Option<&str>,
    requested: Option<&str>,
) -> CanvasResult<Option<String>> {
    let Some(id) = chat_id else {
        return Ok(requested.map(str::to_owned));
    };

    let scoped = format!("chat-{id}");

    if requested.is_some_and(|name| name != scoped) {
        return Err(CanvasError::Conflict(
            "Canvas belongs to a different chat.".to_owned(),
        ));
    }

    Ok(Some(scoped))
}

pub(super) fn commit_scene(root: &Path, scene: &mut Scene) -> CanvasResult<Scene> {
    scene.revision = scene.revision.saturating_add(1);
    scene.updated_at = now_iso8601();
    validate_scene(scene)?;
    write_json_atomic(root, &format!("{}.excalidraw", scene.name), scene)?;
    Ok(scene.clone())
}

pub(super) fn check_revision(scene: &Scene, expected: Option<u64>) -> CanvasResult<()> {
    if let Some(rev) = expected.filter(|r| *r != scene.revision) {
        return Err(CanvasError::RevisionConflict {
            expected_revision: rev,
            current_revision: scene.revision,
        });
    }

    Ok(())
}
