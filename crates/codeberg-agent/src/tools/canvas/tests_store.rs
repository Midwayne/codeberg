use crate::tools::canvas::{
    canvas_tool_specs, compute_etag, execute_canvas_tool, valid_canvas_name, validate_scene_value,
    CanvasError, CanvasRecovery, CanvasStore, ElementInput, Mutation,
};
use serde_json::{json, Value};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::sync::Arc;
use std::thread;
use tempfile::tempdir;

#[test]
fn validates_canvas_names_and_rejects_reserved_names() {
    assert!(valid_canvas_name("chat-abc_123").is_ok());
    assert!(valid_canvas_name("A").is_ok());

    for bad in ["", "index", "settings", "-lead", "../evil", "a/b", "a b"] {
        assert!(valid_canvas_name(bad).is_err(), "expected {bad:?} to fail");
    }

    assert!(valid_canvas_name(&"a".repeat(81)).is_err());
}

#[test]
fn canvas_store_crud_scoping_revision_conflict_and_etag() {
    let dir = tempdir().unwrap();
    let store = CanvasStore::new(dir.path().to_path_buf(), "/canvas", false);

    assert!(!store.available());
    assert!(canvas_tool_specs(&store).is_empty());

    store.configure(true).unwrap();
    assert!(store.available());
    assert_eq!(canvas_tool_specs(&store).len(), 7);

    let chat = store.for_chat("session_1").unwrap();
    let created = chat.ensure().unwrap();
    assert_eq!(created.name, "chat-session_1");
    assert_eq!(created.revision, 0);
    assert_eq!(created.kind, "excalidraw");
    assert_eq!(created.version, 2);
    assert_eq!(created.source, "codeberg");

    let tag0 = chat.etag(&created);
    assert!(tag0.starts_with('"') && tag0.ends_with('"'));

    let err = chat.current(Some("chat-other")).unwrap_err();
    assert_eq!(err.code(), "conflict");

    let add_mutation = Mutation {
        revision: Some(0),
        elements: Some(vec![
            ElementInput {
                id: Some("api".to_owned()),
                role: Some("service".to_owned()),
                text: Some("API".to_owned()),
                ..ElementInput::default()
            },
            ElementInput {
                id: Some("db".to_owned()),
                role: Some("datastore".to_owned()),
                text: Some("Postgres".to_owned()),
                ..ElementInput::default()
            },
            ElementInput {
                id: Some("req".to_owned()),
                kind: Some("arrow".to_owned()),
                from: Some("api".to_owned()),
                to: Some("db".to_owned()),
                text: Some("query".to_owned()),
                ..ElementInput::default()
            },
        ]),
        ..Mutation::default()
    };

    let updated = chat.change("add", &add_mutation).unwrap();
    assert_eq!(updated.revision, 1);
    assert_ne!(chat.etag(&updated), tag0);

    // Raw on-disk JSON matches backend/src/local_views/canvas expectations.
    let disk_raw = fs::read_to_string(dir.path().join("chat-session_1.excalidraw")).unwrap();
    let disk_json: Value = serde_json::from_str(&disk_raw).unwrap();
    assert!(validate_scene_value(&disk_json).is_ok());

    let conflict = chat
        .change(
            "clear",
            &Mutation {
                revision: Some(0),
                ..Mutation::default()
            },
        )
        .unwrap_err();
    assert!(matches!(
        conflict,
        CanvasError::RevisionConflict {
            expected_revision: 0,
            current_revision: 1
        }
    ));

    let desc = chat.describe(&updated, 0, 50);
    assert_eq!(desc["total"], 3);
    assert_eq!(desc["elements"][2]["from"], "api");
    assert_eq!(desc["elements"][2]["to"], "db");

    assert_eq!(compute_etag(dir.path(), &updated), chat.etag(&updated));
}

#[test]
fn browser_save_filters_app_state_and_syncs_arrow_bindings() {
    let dir = tempdir().unwrap();
    let store = CanvasStore::new(dir.path().to_path_buf(), "/canvas", true);
    let chat = store.for_chat("browser1").unwrap();
    let scene = chat.ensure().unwrap();

    let mut incoming = serde_json::to_value(&scene).unwrap();
    incoming["appState"] = json!({
        "viewBackgroundColor": "#fafafa",
        "gridModeEnabled": true,
        "selectedElementIds": { "a": true },
        "scrollX": 420
    });
    incoming["elements"] = json!([
        {
            "id": "a",
            "type": "rectangle",
            "x": 0.0,
            "y": 0.0,
            "width": 100.0,
            "height": 60.0,
            "angle": 0.0,
            "strokeWidth": 2.0,
            "opacity": 100.0,
            "groupIds": [],
            "version": 1,
            "isDeleted": false
        },
        {
            "id": "b",
            "type": "rectangle",
            "x": 200.0,
            "y": 0.0,
            "width": 100.0,
            "height": 60.0,
            "angle": 0.0,
            "strokeWidth": 2.0,
            "opacity": 100.0,
            "groupIds": [],
            "version": 1,
            "isDeleted": false
        },
        {
            "id": "arr",
            "type": "arrow",
            "x": 100.0,
            "y": 30.0,
            "width": 100.0,
            "height": 0.0,
            "angle": 0.0,
            "strokeWidth": 2.0,
            "opacity": 100.0,
            "groupIds": [],
            "version": 1,
            "isDeleted": false,
            "points": [[0.0, 0.0], [100.0, 0.0]],
            "startBinding": { "elementId": "b", "focus": 0.0, "gap": 4.0 },
            "endBinding": null,
            "customData": { "codeberg": { "from": "a", "to": "b" } }
        }
    ]);

    let saved = chat.save_browser(&incoming).unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(
        saved.app_state.get("viewBackgroundColor"),
        Some(&json!("#fafafa"))
    );
    assert!(!saved.app_state.contains_key("selectedElementIds"));
    assert!(!saved.app_state.contains_key("scrollX"));

    let codeberg = &saved.elements[2]["customData"]["codeberg"];
    assert_eq!(codeberg["from"], "b");
    assert!(codeberg.get("to").is_none());
}

#[cfg(unix)]
#[test]
fn rejects_symlinks_and_recovers_abandoned_pid_lock() {
    let dir = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let target = outside.path().join("secret.json");
    fs::write(&target, r#"{"enabled":true}"#).unwrap();

    symlink(&target, dir.path().join("settings.json")).unwrap();
    let store = CanvasStore::new(dir.path().to_path_buf(), "/canvas", false);

    assert!(store.settings().is_err());
    assert!(store.configure(true).is_err());

    // Dead PID lock file should be recovered automatically.
    let lock_dir = tempdir().unwrap();
    fs::write(lock_dir.path().join(".write-lock"), "99999999").unwrap();
    let clean = CanvasStore::new(lock_dir.path().to_path_buf(), "/canvas", true);
    assert!(clean.configure(true).is_ok());
}

#[test]
fn concurrent_writes_serialize_without_corruption() {
    let dir = tempdir().unwrap();
    let store = Arc::new(CanvasStore::new(dir.path().to_path_buf(), "/canvas", true));
    let chat = store.for_chat("concurrent").unwrap();
    chat.ensure().unwrap();

    let mut handles = Vec::new();

    for i in 0..8 {
        let store_clone = Arc::clone(&store);
        handles.push(thread::spawn(move || {
            let scoped = store_clone.for_chat("concurrent").unwrap();

            for attempt in 0..10 {
                let current = scoped.current(None).unwrap();
                let res = scoped.change(
                    "add",
                    &Mutation {
                        revision: Some(current.revision),
                        elements: Some(vec![ElementInput {
                            id: Some(format!("node-{i}-{attempt}")),
                            role: Some("step".to_owned()),
                            text: Some(format!("Step {i}-{attempt}")),
                            ..ElementInput::default()
                        }]),
                        ..Mutation::default()
                    },
                );

                if res.is_ok() {
                    return true;
                }
            }

            false
        }));
    }

    let successes = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|ok| *ok)
        .count();

    assert_eq!(successes, 8);
    let final_scene = chat.current(None).unwrap();
    assert_eq!(final_scene.revision, 8);
    assert_eq!(
        final_scene
            .elements
            .iter()
            .filter(|el| el.get("containerId").is_none())
            .count(),
        8
    );
}

#[test]
fn tool_execution_enforces_revision_conflict_retry_limit() {
    let dir = tempdir().unwrap();
    let store = CanvasStore::new(dir.path().to_path_buf(), "/canvas", true);
    let mut recovery = CanvasRecovery::new();

    let added = execute_canvas_tool(
        &store,
        "retry1",
        "add",
        &json!({ "revision": 0, "elements": [{ "id": "n1", "text": "One" }] }),
        &mut recovery,
    );
    assert_eq!(added["revision"], 1);

    let missing_rev = execute_canvas_tool(&store, "retry1", "clear", &json!({}), &mut recovery);
    assert_eq!(missing_rev["code"], "CANVAS_REVISION_REQUIRED");
    assert_eq!(missing_rev["applied"], false);

    let r1 = execute_canvas_tool(
        &store,
        "retry1",
        "clear",
        &json!({ "revision": 0 }),
        &mut recovery,
    );
    assert_eq!(r1["code"], "CANVAS_REVISION_CONFLICT");
    assert_eq!(r1["retryable"], true);

    let r2 = execute_canvas_tool(
        &store,
        "retry1",
        "clear",
        &json!({ "revision": 0 }),
        &mut recovery,
    );
    assert_eq!(r2["retryable"], true);

    let r3 = execute_canvas_tool(
        &store,
        "retry1",
        "clear",
        &json!({ "revision": 0 }),
        &mut recovery,
    );
    assert_eq!(r3["retryable"], false);

    let r4 = execute_canvas_tool(
        &store,
        "retry1",
        "clear",
        &json!({ "revision": 1 }),
        &mut recovery,
    );
    assert_eq!(r4["code"], "CANVAS_RETRY_LIMIT");
    assert_eq!(r4["applied"], false);
}

#[test]
fn chat_scoped_list_ignores_other_chats_without_conflict() {
    let dir = tempdir().unwrap();
    let store = CanvasStore::new(dir.path().to_path_buf(), "/canvas", true);

    let chat_a = store.for_chat("alpha").unwrap();
    let chat_b = store.for_chat("beta").unwrap();
    chat_a.ensure().unwrap();
    chat_b.ensure().unwrap();

    let listed_a = chat_a.list().unwrap();
    assert_eq!(listed_a.len(), 1);
    assert_eq!(listed_a[0]["name"], "chat-alpha");

    let listed_all = store.list().unwrap();
    assert_eq!(listed_all.len(), 2);
}

#[cfg(unix)]
#[test]
fn canvas_lock_rejects_symlinked_root_directory() {
    let holder = tempdir().unwrap();
    let target = tempdir().unwrap();
    let link_root = holder.path().join("canvas-link");
    symlink(target.path(), &link_root).unwrap();

    let store = CanvasStore::new(link_root, "/canvas", true);
    assert!(store.configure(true).is_err());
    assert!(!target.path().join(".write-lock").exists());
}
