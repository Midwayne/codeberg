use codeberg_d::session_page::{json_page, sqlite_page};
use codeberg_d::session_search::{sqlite_search, Scope};
use codeberg_d::session_store::{
    fold_persistence_chunks, is_valid_message_id, is_valid_session_id, normalize_session_title,
    reconstruct_assistant_message, save_run_session, BackendKind, ModelSelection, RunSnapshot,
    SaveRunOutcome, SessionError, SessionPatch, SessionRecord, SessionStore, UpsertInput,
    WriteGate, SPILL_CHARS,
};
use codeberg_d::sidebar::{json_recovery, json_rows, sqlite_rows};
use serde_json::{json, Value};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tempfile::tempdir;

fn user_msg(id: &str, text: &str) -> Value {
    json!({
        "id": id,
        "role": "user",
        "parts": [{ "type": "text", "text": text }],
    })
}

fn assistant_msg(id: &str, text: &str) -> Value {
    json!({
        "id": id,
        "role": "assistant",
        "parts": [{ "type": "text", "text": text }],
    })
}

fn open_pair(dir: &std::path::Path, kind: BackendKind) -> SessionStore {
    match kind {
        BackendKind::Json => SessionStore::open_json(dir).unwrap(),
        BackendKind::Sqlite => SessionStore::open_sqlite(dir).unwrap(),
    }
}

#[test]
fn validates_session_ids_message_ids_and_titles() {
    assert!(is_valid_session_id("a1b2c3"));
    assert!(is_valid_session_id("My-Session_1"));
    assert!(!is_valid_session_id(""));
    assert!(!is_valid_session_id("../etc/passwd"));
    assert!(!is_valid_session_id("a/b"));
    assert!(!is_valid_session_id("a.b"));
    assert!(!is_valid_session_id(&"x".repeat(65)));

    assert!(is_valid_message_id("msg-1"));
    assert!(!is_valid_message_id(""));
    assert!(!is_valid_message_id(&"m".repeat(201)));

    assert_eq!(
        normalize_session_title("  Auth   flow \n check "),
        Some("Auth flow check".to_owned())
    );
    assert_eq!(normalize_session_title("   "), None);
    assert_eq!(normalize_session_title(&"t".repeat(201)), None);
}

#[tokio::test]
async fn json_and_sqlite_parity_upsert_patch_rename_pins_retitle_and_delete() {
    for kind in [BackendKind::Json, BackendKind::Sqlite] {
        let dir = tempdir().unwrap();
        let store = open_pair(dir.path(), kind);

        let initial = store
            .upsert(UpsertInput {
                id: "chat_1".into(),
                title: Some("First question".into()),
                parent_id: Some("parent_0".into()),
                messages: vec![
                    user_msg("u1", "How does auth work?"),
                    assistant_msg("a1", "Via signed tokens."),
                ],
                model: Some(Some(ModelSelection {
                    key: "openai:large".into(),
                    effort: "high".into(),
                })),
                ..Default::default()
            })
            .await
            .unwrap();

        assert_eq!(initial.title, "First question");
        assert_eq!(initial.parent_id.as_deref(), Some("parent_0"));
        assert_eq!(initial.pinned, Some(false));
        assert_eq!(initial.archived, Some(false));

        let loaded = store.load("chat_1").await.unwrap().unwrap();
        assert_eq!(loaded, initial);

        let paged = store.page("chat_1", 1, 1).await.unwrap().unwrap();
        assert_eq!(
            paged.messages,
            vec![assistant_msg("a1", "Via signed tokens.")]
        );

        // Message pins preserve updatedAt and survive saves when message exists.
        let pins = store.set_message_pin("chat_1", "a1", true).await.unwrap();
        assert_eq!(pins, Some(vec!["a1".to_owned()]));

        let pins = store
            .set_message_pin("chat_1", "pending-reply", true)
            .await
            .unwrap();
        assert_eq!(
            pins,
            Some(vec!["a1".to_owned(), "pending-reply".to_owned()])
        );

        let meta_after_pin = store.meta("chat_1").await.unwrap().unwrap();
        assert_eq!(meta_after_pin.updated_at, initial.updated_at);
        assert_eq!(meta_after_pin.turns, 1);

        // Save keeps pins for messages present and drops unlanded ones.
        let after_second_save = store
            .upsert(UpsertInput {
                id: "chat_1".into(),
                title: Some("Derived overwrite attempt".into()),
                messages: vec![
                    user_msg("u1", "How does auth work?"),
                    assistant_msg("a1", "Via signed tokens."),
                    user_msg("u2", "And refresh?"),
                ],
                server_run_id: Some("run_1".into()),
                responded: true,
                ..Default::default()
            })
            .await
            .unwrap();

        assert_eq!(
            after_second_save.pinned_message_ids,
            Some(vec!["a1".to_owned()])
        );
        assert!(after_second_save.responded_at.is_some());

        let summaries = store.list().await.unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].unread, Some(true));
        assert_eq!(summaries[0].turns, 2);

        // Browser save without server_run_id cannot replace server-owned messages,
        // but a browser model update still applies.
        let updated_model = ModelSelection {
            key: "anthropic:sonnet".into(),
            effort: "medium".into(),
        };
        let blocked = store
            .upsert(UpsertInput {
                id: "chat_1".into(),
                messages: vec![],
                model: Some(Some(updated_model.clone())),
                ..Default::default()
            })
            .await
            .unwrap();

        assert_eq!(blocked.messages.len(), 3);
        assert_eq!(blocked.model, Some(updated_model));
        assert_eq!(blocked.server_run_id.as_deref(), Some("run_1"));

        // Patch: title, pinned, archived, read, clear model.
        let patched = store
            .patch(
                "chat_1",
                SessionPatch {
                    title: Some("Auth Investigation".into()),
                    pinned: Some(true),
                    archived: Some(true),
                    read: true,
                    model: Some(None),
                    expected_revision: None,
                },
            )
            .await
            .unwrap()
            .unwrap();

        assert_eq!(patched.title, "Auth Investigation");
        assert_eq!(patched.title_edited, Some(true));
        assert_eq!(patched.pinned, Some(true));
        assert_eq!(patched.archived, Some(true));
        assert_eq!(patched.model, None);
        assert!(patched.read_at.unwrap() >= patched.responded_at.unwrap());
        assert_eq!(patched.updated_at, after_second_save.updated_at);

        // Unread cleared after read patch.
        assert_eq!(store.list().await.unwrap()[0].unread, None);

        // Renamed title survives later upsert and retitle.
        let after_rename_upsert = store
            .upsert(UpsertInput {
                id: "chat_1".into(),
                title: Some("Auto title".into()),
                messages: patched.messages.clone(),
                server_run_id: Some("run_2".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(after_rename_upsert.title, "Auth Investigation");
        assert_eq!(after_rename_upsert.title_edited, Some(true));

        let retitled_skipped = store
            .retitle("chat_1", "Model Title", "run_2", "ignored")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(retitled_skipped.title, "Auth Investigation");

        // Retitle succeeds on unedited chat when run_id matches.
        store
            .upsert(UpsertInput {
                id: "chat_2".into(),
                title: Some("New chat".into()),
                messages: vec![user_msg("q1", "Explain indexing")],
                server_run_id: Some("run_a".into()),
                ..Default::default()
            })
            .await
            .unwrap();

        let before_retitle = store.meta("chat_2").await.unwrap().unwrap();
        let retitled = store
            .retitle("chat_2", "Indexing overview", "run_a", "qhash_1")
            .await
            .unwrap()
            .unwrap();

        assert_eq!(retitled.title, "Indexing overview");
        assert_eq!(retitled.titled_questions.as_deref(), Some("qhash_1"));
        assert_eq!(retitled.updated_at, before_retitle.updated_at);

        // Stale run_id with non-matching questions hash is ignored.
        let stale_retitle = store
            .retitle("chat_2", "Stale title", "old_run", "wrong_hash")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stale_retitle.title, "Indexing overview");

        // Side files are removed on delete.
        let run_dir = dir.path().join(".runs/chat_1/run_1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("events.jsonl"), "{}\n").unwrap();
        fs::create_dir_all(dir.path().join(".worklists")).unwrap();
        fs::write(dir.path().join(".worklists/chat_1.json"), "{}").unwrap();

        store.remove("chat_1").await.unwrap();
        assert!(store.load("chat_1").await.unwrap().is_none());
        assert!(!run_dir.exists());
        assert!(!dir.path().join(".worklists/chat_1.json").exists());

        // Removing a missing session is a safe no-op.
        store.remove("chat_1").await.unwrap();
    }
}

#[tokio::test]
async fn json_and_sqlite_revision_conflict_rejects_stale_writer() {
    for kind in [BackendKind::Json, BackendKind::Sqlite] {
        let dir = tempdir().unwrap();
        let store = open_pair(dir.path(), kind);

        store
            .upsert(UpsertInput {
                id: "conflict_chat".into(),
                title: Some("Initial".into()),
                messages: vec![user_msg("u1", "hi")],
                ..Default::default()
            })
            .await
            .unwrap();

        let rev1 = store.revision("conflict_chat").await.unwrap().unwrap();

        // Advance the revision via rename.
        store
            .rename("conflict_chat", "Updated Title")
            .await
            .unwrap()
            .unwrap();

        let rev2 = store.revision("conflict_chat").await.unwrap().unwrap();
        assert_ne!(rev1, rev2);

        // Stale patch using rev1 must fail with Conflict.
        let patch_err = store
            .patch(
                "conflict_chat",
                SessionPatch {
                    title: Some("Stale".into()),
                    expected_revision: Some(rev1.clone()),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(patch_err, SessionError::Conflict(_)));

        // Stale upsert using rev1 must fail with Conflict.
        let upsert_err = store
            .upsert(UpsertInput {
                id: "conflict_chat".into(),
                messages: vec![user_msg("u1", "stale")],
                expected_revision: Some(rev1.clone()),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert!(matches!(upsert_err, SessionError::Conflict(_)));

        // Stale remove using rev1 must fail with Conflict.
        let remove_err = store
            .remove_checked("conflict_chat", Some(&rev1))
            .await
            .unwrap_err();
        assert!(matches!(remove_err, SessionError::Conflict(_)));

        // Committed state remains untouched.
        let current = store.meta("conflict_chat").await.unwrap().unwrap();
        assert_eq!(current.title, "Updated Title");
    }
}

#[tokio::test]
async fn remove_older_respects_cutoff_and_pins_for_both_backends() {
    for kind in [BackendKind::Json, BackendKind::Sqlite] {
        let dir = tempdir().unwrap();
        let store = open_pair(dir.path(), kind);

        let old_unpinned = SessionRecord {
            id: "old_unpinned".into(),
            title: "Old".into(),
            title_edited: None,
            titled_questions: None,
            created_at: 100,
            updated_at: 1_000,
            messages: vec![user_msg("u1", "ancient")],
            parent_id: None,
            server_run_id: None,
            pinned: Some(false),
            archived: Some(false),
            responded_at: None,
            read_at: None,
            model: None,
            pinned_message_ids: None,
        };
        let old_pinned = SessionRecord {
            id: "old_pinned".into(),
            pinned: Some(true),
            ..old_unpinned.clone()
        };
        let recent = SessionRecord {
            id: "recent".into(),
            updated_at: 5_000,
            ..old_unpinned.clone()
        };

        store.save(&old_unpinned).await.unwrap();
        store.save(&old_pinned).await.unwrap();
        store.save(&recent).await.unwrap();

        let run_dir = dir.path().join(".runs/old_unpinned/r1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("events.jsonl"), "1234567890\n").unwrap();

        let freed = store.remove_older("old_unpinned", 2_000).await.unwrap();
        assert!(freed.unwrap() >= 11);
        assert!(store.load("old_unpinned").await.unwrap().is_none());
        assert!(!run_dir.exists());

        assert_eq!(store.remove_older("old_pinned", 2_000).await.unwrap(), None);
        assert_eq!(store.remove_older("recent", 2_000).await.unwrap(), None);
        assert!(store.load("old_pinned").await.unwrap().is_some());
        assert!(store.load("recent").await.unwrap().is_some());
    }
}

#[tokio::test]
async fn rejects_mixed_json_and_sqlite_stores() {
    let dir = tempdir().unwrap();

    // Create a JSON session first.
    let json_store = SessionStore::open_json(dir.path()).unwrap();
    json_store
        .upsert(UpsertInput {
            id: "a".into(),
            messages: vec![user_msg("u1", "hi")],
            ..Default::default()
        })
        .await
        .unwrap();

    // Opening as SQLite on a directory containing JSON files must fail.
    let err = SessionStore::open_sqlite(dir.path()).unwrap_err();
    assert!(matches!(err, SessionError::MixedStore(_)));

    // Dropping a sessions.sqlite beside a JSON file causes Auto & Json opens to fail.
    fs::write(dir.path().join("sessions.sqlite"), b"").unwrap();
    assert!(matches!(
        SessionStore::open(dir.path()).unwrap_err(),
        SessionError::MixedStore(_)
    ));
    assert!(matches!(
        SessionStore::open_json(dir.path()).unwrap_err(),
        SessionError::MixedStore(_)
    ));
}

#[tokio::test]
async fn json_blobs_spill_restore_and_patch_without_hydrating() {
    let dir = tempdir().unwrap();
    let store = SessionStore::open_json(dir.path()).unwrap();

    let big_text = "x".repeat(SPILL_CHARS + 32);
    let saved = store
        .upsert(UpsertInput {
            id: "blob_chat".into(),
            title: Some("Blob test".into()),
            messages: vec![user_msg("u1", &big_text)],
            responded: true,
            server_run_id: Some("run_b".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    // Raw JSON on disk holds a $codebergBlob reference, not the huge string.
    let raw = fs::read_to_string(dir.path().join("blob_chat.json")).unwrap();
    assert!(raw.contains("$codebergBlob"));
    assert!(!raw.contains(&big_text));

    // Full load and existing json_page reader both restore the spilled text.
    let loaded = store.load("blob_chat").await.unwrap().unwrap();
    assert_eq!(loaded.messages, saved.messages);

    let paged = json_page(dir.path(), "blob_chat", 0, 10).unwrap();
    assert_eq!(paged["messages"][0]["parts"][0]["text"], big_text);

    // Existing sidebar::json_rows and json_recovery see the written sidecar & savedRunId.
    let rows = json_rows(dir.path()).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], "blob_chat");
    assert_eq!(rows[0]["unread"], true);
    assert!(json_recovery(dir.path()).unwrap().is_empty());

    // Delete blobs directory; metadata patch and message pin still preserve the stored ref!
    let stored_before: Value = serde_json::from_str(&raw).unwrap();
    fs::remove_dir_all(dir.path().join(".blobs/blob_chat")).unwrap();

    store
        .patch(
            "blob_chat",
            SessionPatch {
                archived: Some(true),
                read: true,
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();

    let pins = store
        .set_message_pin("blob_chat", "u1", true)
        .await
        .unwrap();
    assert_eq!(pins, Some(vec!["u1".to_owned()]));

    let raw_after: Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("blob_chat.json")).unwrap())
            .unwrap();
    assert_eq!(raw_after["messages"], stored_before["messages"]);
    assert_eq!(raw_after["archived"], true);
    assert_eq!(raw_after["pinnedMessageIds"], json!(["u1"]));

    // Missing blob resolves to placeholder notice rather than failing load.
    let loaded_missing = store.load("blob_chat").await.unwrap().unwrap();
    assert_eq!(
        loaded_missing.messages[0]["parts"][0]["text"],
        "[This content could not be found on disk.]"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn json_primary_first_unlink_preserves_side_files_on_failure() {
    let dir = tempdir().unwrap();
    let store = SessionStore::open_json(dir.path()).unwrap();

    store
        .upsert(UpsertInput {
            id: "protected".into(),
            messages: vec![user_msg("u1", "important")],
            ..Default::default()
        })
        .await
        .unwrap();

    let run_dir = dir.path().join(".runs/protected/r1");
    fs::create_dir_all(&run_dir).unwrap();
    let events_file = run_dir.join("events.jsonl");
    fs::write(&events_file, "{\"kind\":\"chunk\"}\n").unwrap();

    // Make session root directory read-only so unlinking protected.json fails with EACCES.
    let orig_perms = fs::metadata(dir.path()).unwrap().permissions();
    let mut ro = orig_perms.clone();
    ro.set_mode(0o500);
    fs::set_permissions(dir.path(), ro).unwrap();

    let result = store.remove("protected").await;

    // Restore permissions before assertions so TempDir cleanup always succeeds.
    fs::set_permissions(dir.path(), orig_perms).unwrap();

    assert!(result.is_err());
    assert!(dir.path().join("protected.json").exists());
    assert!(events_file.exists());
    assert!(dir.path().join(".meta/protected.json").exists());

    // Once writable again, remove succeeds cleanly and cleans side files.
    store.remove("protected").await.unwrap();
    assert!(!dir.path().join("protected.json").exists());
    assert!(!events_file.exists());
    assert!(!dir.path().join(".meta/protected.json").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_symlinks_across_json_and_sqlite_stores() {
    let outside = tempdir().unwrap();
    let target_file = outside.path().join("secret.json");
    fs::write(
        &target_file,
        r#"{"id":"evil","title":"secret","createdAt":1,"updatedAt":1,"messages":[]}"#,
    )
    .unwrap();

    // 1. Symlink as the session directory itself is rejected.
    let holder = tempdir().unwrap();
    let link_dir = holder.path().join("sessions-link");
    symlink(outside.path(), &link_dir).unwrap();
    assert!(matches!(
        SessionStore::open_json(&link_dir).unwrap_err(),
        SessionError::Symlink(_)
    ));
    assert!(matches!(
        SessionStore::open_sqlite(&link_dir).unwrap_err(),
        SessionError::Symlink(_)
    ));

    // 2. Symlink as <id>.json is rejected on load, upsert, patch, and remove (target untouched!).
    let json_dir = tempdir().unwrap();
    symlink(&target_file, json_dir.path().join("evil.json")).unwrap();
    let store = SessionStore::open_json(json_dir.path()).unwrap();

    assert!(matches!(
        store.load("evil").await.unwrap_err(),
        SessionError::Symlink(_)
    ));
    assert!(matches!(
        store
            .upsert(UpsertInput {
                id: "evil".into(),
                messages: vec![],
                ..Default::default()
            })
            .await
            .unwrap_err(),
        SessionError::Symlink(_)
    ));
    assert!(matches!(
        store.remove("evil").await.unwrap_err(),
        SessionError::Symlink(_)
    ));
    assert!(target_file.exists());

    // 3. Symlink as sessions.sqlite is rejected.
    let sqlite_dir = tempdir().unwrap();
    let external_db = outside.path().join("external.sqlite");
    fs::write(&external_db, b"").unwrap();
    symlink(&external_db, sqlite_dir.path().join("sessions.sqlite")).unwrap();
    assert!(matches!(
        SessionStore::open_sqlite(sqlite_dir.path()).unwrap_err(),
        SessionError::Symlink(_)
    ));
}

#[tokio::test]
async fn sqlite_store_interoperates_with_existing_sidebar_page_and_search_readers() {
    let dir = tempdir().unwrap();
    let store = SessionStore::open_sqlite(dir.path()).unwrap();

    store
        .upsert(UpsertInput {
            id: "uni_chat".into(),
            title: Some("Unicode Search".into()),
            messages: vec![
                user_msg("m0", "İstanbul authentication"),
                assistant_msg("m1", "雪🍊\"大 token check"),
            ],
            server_run_id: Some("run_u".into()),
            responded: true,
            ..Default::default()
        })
        .await
        .unwrap();

    // Existing sidebar::sqlite_rows reader reads the exact schema.
    let rows = sqlite_rows(dir.path()).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], "uni_chat");
    assert_eq!(rows[0]["turns"], 1);
    assert_eq!(rows[0]["unread"], true);

    // Existing session_page::sqlite_page reads paged messages.
    let page = sqlite_page(dir.path(), "uni_chat", 1, 1).unwrap();
    assert_eq!(page["messages"][0]["id"], "m1");

    // Existing session_search::sqlite_search queries FTS5 trigram index.
    let hits = sqlite_search(dir.path(), "雪🍊\"大", Scope::All).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["messageId"], "m1");

    // Updating drops removed text from FTS5 index.
    store
        .upsert(UpsertInput {
            id: "uni_chat".into(),
            messages: vec![user_msg("m0", "fresh topic")],
            server_run_id: Some("run_u2".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let empty_hits = sqlite_search(dir.path(), "雪🍊\"大", Scope::All).unwrap();
    assert!(empty_hits.is_empty());
    let fresh_hits = sqlite_search(dir.path(), "fresh", Scope::All).unwrap();
    assert_eq!(fresh_hits.len(), 1);
}

#[test]
fn persistence_chunk_folding_matches_node_behavior() {
    let events = vec![
        json!({ "type": "text-delta", "id": "a", "delta": "one" }),
        json!({ "type": "text-delta", "id": "a", "delta": " two" }),
        json!({ "type": "text-delta", "id": "a", "delta": " meta", "providerMetadata": { "source": { "index": 1 } } }),
        json!({ "type": "text-delta", "id": "a", "delta": " three" }),
        json!({ "type": "text-delta", "id": "b", "delta": "other" }),
        json!({ "type": "reasoning-delta", "id": "r", "delta": "why" }),
        json!({ "type": "reasoning-delta", "id": "r", "delta": "?" }),
        json!({ "type": "error", "errorText": "disconnected" }),
        json!({ "type": "reasoning-delta", "id": "r", "delta": "!" }),
    ];

    let folded = fold_persistence_chunks(&events);
    assert_eq!(
        folded,
        vec![
            json!({ "type": "text-delta", "id": "a", "delta": "one two" }),
            json!({ "type": "text-delta", "id": "a", "delta": " meta", "providerMetadata": { "source": { "index": 1 } } }),
            json!({ "type": "text-delta", "id": "a", "delta": " three" }),
            json!({ "type": "text-delta", "id": "b", "delta": "other" }),
            json!({ "type": "reasoning-delta", "id": "r", "delta": "why?" }),
            json!({ "type": "error", "errorText": "disconnected" }),
            json!({ "type": "reasoning-delta", "id": "r", "delta": "!" }),
        ]
    );
}

#[test]
fn reconstructs_assistant_message_across_text_reasoning_tools_sources_files_metadata_and_errors() {
    let events = vec![
        json!({ "type": "start", "messageId": "asst_1", "messageMetadata": { "model": "claude", "usage": { "in": 10 } } }),
        json!({ "type": "start-step" }),
        json!({ "type": "reasoning-start", "id": "r1" }),
        json!({ "type": "reasoning-delta", "id": "r1", "delta": "Think " }),
        json!({ "type": "reasoning-delta", "id": "r1", "delta": "deeply" }),
        json!({ "type": "reasoning-end", "id": "r1" }),
        json!({ "type": "tool-input-start", "toolCallId": "tc1", "toolName": "grep" }),
        json!({ "type": "tool-input-delta", "toolCallId": "tc1", "inputTextDelta": "{\"pattern\":\"auth\"}" }),
        json!({ "type": "tool-input-available", "toolCallId": "tc1", "toolName": "grep", "input": { "pattern": "auth" } }),
        json!({ "type": "tool-output-available", "toolCallId": "tc1", "output": { "matches": 2 } }),
        json!({ "type": "tool-input-available", "toolCallId": "tc2", "toolName": "dynamic_op", "dynamic": true, "input": { "x": 1 } }),
        json!({ "type": "tool-output-error", "toolCallId": "tc2", "errorText": "timed out" }),
        json!({ "type": "source-url", "sourceId": "s1", "url": "https://example.com", "title": "Docs" }),
        json!({ "type": "file", "mediaType": "image/png", "url": "data:image/png;base64,AA==" }),
        json!({ "type": "data-status", "id": "d1", "data": { "phase": "done" } }),
        json!({ "type": "data-ephemeral", "transient": true, "data": { "skip": true } }),
        json!({ "type": "text-start", "id": "t1" }),
        json!({ "type": "text-delta", "id": "t1", "delta": "Auth uses " }),
        json!({ "type": "text-delta", "id": "t1", "delta": "JWT." }),
        json!({ "type": "text-end", "id": "t1" }),
        json!({ "type": "message-metadata", "messageMetadata": { "usage": { "out": 20 } } }),
        json!({ "type": "error", "errorText": "stream closed" }),
        json!({ "type": "abort" }),
        json!({ "type": "finish", "finishReason": "stop" }),
    ];

    let msg = reconstruct_assistant_message(&events).unwrap();
    assert_eq!(msg["id"], "asst_1");
    assert_eq!(msg["role"], "assistant");
    assert_eq!(
        msg["metadata"],
        json!({ "model": "claude", "usage": { "in": 10, "out": 20 } })
    );

    let parts = msg["parts"].as_array().unwrap();
    assert_eq!(parts[0], json!({ "type": "step-start" }));
    assert_eq!(
        parts[1],
        json!({ "type": "reasoning", "id": "r1", "text": "Think deeply", "state": "done" })
    );
    assert_eq!(
        parts[2],
        json!({
            "type": "tool-grep",
            "toolCallId": "tc1",
            "state": "output-available",
            "input": { "pattern": "auth" },
            "output": { "matches": 2 }
        })
    );
    assert_eq!(
        parts[3],
        json!({
            "type": "dynamic-tool",
            "toolName": "dynamic_op",
            "toolCallId": "tc2",
            "state": "output-error",
            "input": { "x": 1 },
            "errorText": "timed out"
        })
    );
    assert_eq!(
        parts[4],
        json!({ "type": "source-url", "sourceId": "s1", "url": "https://example.com", "title": "Docs" })
    );
    assert_eq!(
        parts[5],
        json!({ "type": "file", "mediaType": "image/png", "url": "data:image/png;base64,AA==" })
    );
    assert_eq!(
        parts[6],
        json!({ "type": "data-status", "id": "d1", "data": { "phase": "done" } })
    );
    assert_eq!(
        parts[7],
        json!({ "type": "text", "text": "Auth uses JWT.", "state": "done" })
    );
    assert_eq!(parts.len(), 8);
}

#[tokio::test]
async fn save_run_session_preserves_timestamps_updates_saved_run_marker_and_respects_ownership() {
    let dir = tempdir().unwrap();
    let store = SessionStore::open_json(dir.path()).unwrap();

    let history = vec![user_msg("u1", "How does vector indexing work?")];
    store
        .upsert(UpsertInput {
            id: "run_chat".into(),
            title: Some("New chat".into()),
            messages: history.clone(),
            server_run_id: Some("run_1".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let events = vec![
        json!({ "type": "start", "messageId": "a1" }),
        json!({ "type": "text-start", "id": "t1" }),
        json!({ "type": "text-delta", "id": "t1", "delta": "It uses usearch." }),
        json!({ "type": "text-end", "id": "t1" }),
    ];

    // Wrong serverRunId is ignored.
    let wrong = save_run_session(
        &store,
        &RunSnapshot {
            chat_id: "run_chat",
            run_id: "older_run",
            history: &history,
            events: &events,
            recovering: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(wrong, SaveRunOutcome::Skipped);

    // Matching serverRunId saves the reconstructed assistant message and derives title.
    let saved = match save_run_session(
        &store,
        &RunSnapshot {
            chat_id: "run_chat",
            run_id: "run_1",
            history: &history,
            events: &events,
            recovering: None,
        },
    )
    .await
    .unwrap()
    {
        SaveRunOutcome::Saved(rec) => *rec,
        other => panic!("expected Saved, got {other:?}"),
    };

    assert_eq!(saved.title, "How does vector indexing work?");
    assert_eq!(saved.messages.len(), 2);
    assert_eq!(saved.messages[1]["id"], "a1");
    assert!(saved.responded_at.is_some());

    // Simulate a restart over a legacy chat whose sidecar lacks savedRunId.
    fs::remove_file(dir.path().join(".meta/run_chat.json")).unwrap();
    let reopened = SessionStore::open_json(dir.path()).unwrap();
    let recovering = reopened.meta("run_chat").await.unwrap().unwrap();
    assert!(!reopened.has_saved_run(&recovering).await.unwrap());

    // Re-running save_run_session with identical messages preserves timestamps/title
    // and marks savedRunId in the sidecar!
    let outcome = save_run_session(
        &reopened,
        &RunSnapshot {
            chat_id: "run_chat",
            run_id: "run_1",
            history: &history,
            events: &events,
            recovering: Some(&recovering),
        },
    )
    .await
    .unwrap();
    assert_eq!(outcome, SaveRunOutcome::Unchanged);

    let after = reopened.load("run_chat").await.unwrap().unwrap();
    assert_eq!(after.updated_at, saved.updated_at);
    assert_eq!(after.responded_at, saved.responded_at);
    assert_eq!(after.title, saved.title);

    assert!(reopened.has_saved_run(&recovering).await.unwrap());
    assert!(json_recovery(dir.path()).unwrap().is_empty());

    // Deleted chat is never resurrected by a late recovery save.
    reopened.remove("run_chat").await.unwrap();
    let resurrected = save_run_session(
        &reopened,
        &RunSnapshot {
            chat_id: "run_chat",
            run_id: "run_1",
            history: &history,
            events: &events,
            recovering: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(resurrected, SaveRunOutcome::Skipped);
    assert!(reopened.load("run_chat").await.unwrap().is_none());
}

#[tokio::test]
async fn concurrent_upsert_and_flag_toggle_preserve_metadata_under_store_lock() {
    for kind in [BackendKind::Json, BackendKind::Sqlite] {
        let dir = tempdir().unwrap();
        let store = open_pair(dir.path(), kind);

        store
            .upsert(UpsertInput {
                id: "race_chat".into(),
                title: Some("Example".into()),
                messages: vec![user_msg("a", "first")],
                ..Default::default()
            })
            .await
            .unwrap();

        let (flags_res, upsert_res) = tokio::join!(
            store.set_flags("race_chat", Some(true), Some(true)),
            store.upsert(UpsertInput {
                id: "race_chat".into(),
                title: Some("Example".into()),
                messages: vec![user_msg("a", "first"), user_msg("b", "second")],
                ..Default::default()
            }),
        );

        flags_res.unwrap().unwrap();
        upsert_res.unwrap();

        let final_rec = store.load("race_chat").await.unwrap().unwrap();
        assert_eq!(final_rec.pinned, Some(true));
        assert_eq!(final_rec.archived, Some(true));
        assert_eq!(final_rec.messages.len(), 2);
    }
}

#[test]
fn reconstruct_handles_approvals_reset_step_citations_and_missing_id() {
    assert_eq!(
        reconstruct_assistant_message(&[json!({ "type": "text-start", "id": "t1" })]),
        None
    );

    let events = vec![
        json!({ "type": "start", "messageId": "m1" }),
        json!({ "type": "start-step" }),
        json!({ "type": "text-start", "id": "t0" }),
        json!({ "type": "text-delta", "id": "t0", "delta": "Kept step." }),
        json!({ "type": "text-end", "id": "t0", "citations": [{ "id": "c1" }] }),
        json!({ "type": "start-step" }),
        json!({ "type": "text-start", "id": "t_drop" }),
        json!({ "type": "text-delta", "id": "t_drop", "delta": "Discarded" }),
        json!({ "type": "reset-step" }),
        json!({ "type": "tool-input-available", "toolCallId": "tc_app", "toolName": "shell", "input": { "cmd": "ls" } }),
        json!({ "type": "tool-approval-request", "toolCallId": "tc_app", "approvalId": "ap1", "reason": "confirm" }),
        json!({ "type": "tool-approval-response", "approvalId": "ap1", "approved": false, "reason": "denied by user" }),
        json!({ "type": "tool-output-denied", "toolCallId": "tc_app" }),
        json!({ "type": "source-document", "sourceId": "doc1", "mediaType": "text/plain", "title": "Spec", "filename": "spec.md" }),
    ];

    let msg = reconstruct_assistant_message(&events).unwrap();
    let parts = msg["parts"].as_array().unwrap();

    assert_eq!(parts[0], json!({ "type": "step-start" }));
    assert_eq!(
        parts[1],
        json!({ "type": "text", "text": "Kept step.", "state": "done", "citations": [{ "id": "c1" }] })
    );
    assert_eq!(parts[2], json!({ "type": "step-start" }));
    assert_eq!(parts[3]["state"], "output-denied");
    assert_eq!(parts[3]["approval"]["id"], "ap1");
    assert_eq!(parts[3]["approval"]["approved"], false);
    assert_eq!(parts[3]["approval"]["reason"], "denied by user");
    assert_eq!(
        parts[4],
        json!({ "type": "source-document", "sourceId": "doc1", "mediaType": "text/plain", "title": "Spec", "filename": "spec.md" })
    );
}

#[test]
fn write_gate_coordinates_ordinary_writes_cleanup_resources_and_active_searches() {
    let searching = Arc::new(AtomicBool::new(false));
    let gate = WriteGate::with_searching({
        let searching = Arc::clone(&searching);
        move || searching.load(Ordering::SeqCst)
    });

    assert!(!gate.busy());

    // Concurrent ordinary writes are permitted.
    let w1 = gate.try_acquire_write().unwrap();
    let w2 = gate.try_acquire_write().unwrap();
    assert!(gate.busy());
    assert_eq!(gate.active_writes(), 2);

    // Cleanup is blocked while any ordinary write is active.
    assert!(matches!(
        gate.try_acquire_cleanup().unwrap_err(),
        SessionError::Busy(_)
    ));

    drop(w1);
    assert!(matches!(
        gate.try_acquire_cleanup().unwrap_err(),
        SessionError::Busy(_)
    ));
    drop(w2);
    assert!(!gate.busy());

    // Cleanup is blocked while a search run is active.
    searching.store(true, Ordering::SeqCst);
    assert!(matches!(
        gate.try_acquire_cleanup().unwrap_err(),
        SessionError::Busy(_)
    ));
    searching.store(false, Ordering::SeqCst);

    // Active cleanup blocks both ordinary writes and overlapping cleanups.
    let cleanup = gate.try_acquire_cleanup().unwrap();
    assert!(gate.busy());
    assert!(matches!(
        gate.try_acquire_write().unwrap_err(),
        SessionError::Busy(_)
    ));
    assert!(matches!(
        gate.try_acquire_cleanup().unwrap_err(),
        SessionError::Busy(_)
    ));

    drop(cleanup);
    assert!(!gate.busy());

    // Resource lock blocks both ordinary writes and cleanup.
    let resource = gate.try_acquire_resource().unwrap();
    assert!(gate.busy());
    assert!(matches!(
        gate.try_acquire_write().unwrap_err(),
        SessionError::Busy(_)
    ));
    assert!(matches!(
        gate.try_acquire_cleanup().unwrap_err(),
        SessionError::Busy(_)
    ));

    drop(resource);
    assert!(!gate.busy());
    let _final_write = gate.try_acquire_write().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn sqlite_open_allows_symlinked_ancestor_but_rejects_symlinked_db_file() {
    let home = tempdir().unwrap();
    let real = home.path().join("real");
    let store_dir = real.join("store");
    let alias = home.path().join("alias");
    fs::create_dir_all(&store_dir).unwrap();
    symlink(&real, &alias).unwrap();

    let store = SessionStore::open_sqlite(alias.join("store")).unwrap();
    let saved = store
        .upsert(UpsertInput {
            id: "ancestor_chat".into(),
            title: Some("Ancestor symlink".into()),
            messages: vec![user_msg("u1", "hello")],
            ..Default::default()
        })
        .await
        .unwrap();

    let loaded = store.load("ancestor_chat").await.unwrap().unwrap();
    assert_eq!(loaded, saved);

    let symlinked_file_dir = home.path().join("db-symlink");
    fs::create_dir(&symlinked_file_dir).unwrap();
    symlink(
        store_dir.join("sessions.sqlite"),
        symlinked_file_dir.join("sessions.sqlite"),
    )
    .unwrap();

    assert!(matches!(
        SessionStore::open_sqlite(symlinked_file_dir),
        Err(SessionError::Symlink(_))
    ));
}
