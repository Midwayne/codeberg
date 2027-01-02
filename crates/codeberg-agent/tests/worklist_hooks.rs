use codeberg_agent::hooks::{
    apply_prompt_hooks_to_messages, apply_prompt_hooks_to_text, default_prompt_hooks,
    parse_slash_command, prompt_command_catalog, HookMessage, HookPart,
};
use codeberg_agent::worklist::{
    add_entries, empty_worklist, handle_worklist_add, handle_worklist_read, handle_worklist_retire,
    is_valid_session_id, query_worklist, retire_entry, NewEntry, ReadInput, RetireInput,
    WorklistError, WorklistStore, MAX_WORKLIST_ENTRIES,
};
use serde_json::json;
use tempfile::tempdir;

#[test]
fn worklist_add_dedup_retire_and_query_behavior() {
    let mut data = empty_worklist();
    let add = add_entries(
        &mut data,
        &[
            NewEntry {
                text: "  Router lives in router.rs  ".into(),
                tags: Some(vec![" Finding ".into(), "finding".into(), "Arch".into()]),
            },
            NewEntry {
                text: "Router lives in router.rs".into(),
                tags: None,
            },
        ],
        Some("researcher"),
        "2027-01-01T00:00:00Z",
    )
    .unwrap();

    assert_eq!(add.added.len(), 1);
    assert_eq!(add.added[0].id, "w1");
    assert_eq!(
        add.added[0].tags.as_deref(),
        Some(&["finding".into(), "arch".into()][..])
    );
    assert_eq!(add.added[0].by.as_deref(), Some("researcher"));
    assert_eq!(add.duplicates.len(), 1);
    assert_eq!(add.duplicates[0].id, "w1");

    let retired = retire_entry(
        &mut data,
        &RetireInput {
            id: "w1".into(),
            reason: Some("moved".into()),
            correction: Some("Router lives in web/runtime/router.rs".into()),
        },
        None,
        "2027-01-01T00:01:00Z",
    )
    .unwrap();
    assert_eq!(retired.correction.as_ref().unwrap().id, "w2");
    assert_eq!(
        retired
            .retired
            .retired
            .as_ref()
            .unwrap()
            .replaced_by
            .as_deref(),
        Some("w2")
    );

    let active = query_worklist(
        &data,
        &ReadInput {
            tag: Some("ARCH".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(active.entries.len(), 1);
    assert_eq!(active.entries[0].id, "w2");
    assert_eq!(active.retired, 1);

    let with_retired = query_worklist(
        &data,
        &ReadInput {
            pattern: Some(r"router\.rs\b".into()),
            regex: Some(true),
            include_retired: Some(true),
            limit: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(with_retired.matched, 2);
    assert_eq!(with_retired.entries[0].id, "w2");
    assert!(with_retired.note.is_some());

    let missing = retire_entry(
        &mut data,
        &RetireInput {
            id: "w999".into(),
            reason: None,
            correction: None,
        },
        None,
        "2027-01-01T00:02:00Z",
    )
    .unwrap_err();
    assert!(matches!(missing, WorklistError::NotFound(_)));
    assert_eq!(missing.code(), "worklist_entry_not_found");
}

#[test]
fn worklist_enforces_max_entries_limit_with_partial_add() {
    let mut data = empty_worklist();

    for batch in 0..(MAX_WORKLIST_ENTRIES / 20) {
        let items: Vec<NewEntry> = (0..20)
            .map(|i| NewEntry {
                text: format!("entry-{batch}-{i}"),
                tags: None,
            })
            .collect();
        add_entries(&mut data, &items, None, "2027-01-01T00:00:00Z").unwrap();
    }

    let overflow = add_entries(
        &mut data,
        &[NewEntry {
            text: "overflow-item".into(),
            tags: None,
        }],
        None,
        "2027-01-01T00:00:00Z",
    )
    .unwrap();

    assert!(overflow.added.is_empty());
    assert_eq!(
        overflow.not_added.as_deref(),
        Some(&["overflow-item".into()][..])
    );
    assert!(overflow.note.is_some());
}

#[tokio::test]
async fn worklist_store_persists_atomically_and_rejects_bad_session_ids() {
    assert!(!is_valid_session_id("../escape"));
    assert!(!is_valid_session_id("a/b"));
    assert!(!is_valid_session_id(".."));
    assert!(is_valid_session_id("chat_01-abc.2"));

    let dir = tempdir().unwrap();
    assert!(WorklistStore::for_session(dir.path(), "../bad").is_err());

    let store = WorklistStore::for_session(dir.path(), "chat-1").unwrap();
    handle_worklist_add(
        &store,
        &[NewEntry {
            text: "persisted finding".into(),
            tags: Some(vec!["finding".into()]),
        }],
        None,
    )
    .await
    .unwrap();

    handle_worklist_retire(
        &store,
        &RetireInput {
            id: "w1".into(),
            reason: Some("updated".into()),
            correction: Some("corrected finding".into()),
        },
        None,
    )
    .await
    .unwrap();

    let reloaded = WorklistStore::for_session(dir.path(), "chat-1").unwrap();
    let res = handle_worklist_read(
        &reloaded,
        &ReadInput {
            include_retired: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(res.entries.len(), 2);
}

#[test]
fn hooks_parse_commands_expose_catalog_and_preserve_non_text_parts() {
    assert!(parse_slash_command("plain question").is_none());
    assert!(parse_slash_command("/").is_none());

    let parsed = parse_slash_command("  /ENHANCE   fix auth\nline two  ").unwrap();
    assert_eq!(parsed.trigger, "/enhance");
    assert_eq!(parsed.args, "fix auth\nline two");

    let hooks = default_prompt_hooks();
    let catalog = prompt_command_catalog(&hooks);
    let triggers: Vec<&str> = catalog.iter().map(|c| c.trigger.as_str()).collect();
    assert_eq!(triggers, vec!["/enhance", "/dumb", "/solo"]);

    let serialized = serde_json::to_value(&catalog[0]).unwrap();
    assert_eq!(serialized["argHint"], json!("<request>"));

    let empty_enhance = apply_prompt_hooks_to_text("/enhance", &hooks);
    assert!(empty_enhance.contains("without a prompt"));

    let attachment = HookPart::Other {
        value: json!({ "type": "file", "url": "data:image/png;base64,AA==" }),
    };
    let messages = vec![
        HookMessage::user_text("/solo earlier"),
        HookMessage {
            role: "user".into(),
            parts: vec![
                HookPart::Text {
                    text: "/dumb why is login slow".into(),
                },
                attachment.clone(),
            ],
        },
    ];

    let rewritten = apply_prompt_hooks_to_messages(&messages, &hooks);
    // Only the last user message is rewritten.
    assert_eq!(rewritten[0].text(), "/solo earlier");
    assert!(rewritten[1].text().contains("why is login slow"));
    assert_eq!(rewritten[1].parts.len(), 2);
    assert_eq!(rewritten[1].parts[1], attachment);

    let solo = apply_prompt_hooks_to_text("/solo trace request lifecycle", &hooks);
    assert!(solo.contains("run_subagents"));
    assert!(solo.contains("message_subagent"));
    assert!(!solo.contains("spawn_subagent"));
    assert!(!solo.contains("message_agent"));
}

#[tokio::test]
async fn worklist_store_serializes_concurrent_updates_across_separate_instances() {
    let dir = tempdir().unwrap();
    let alt_path = dir.path().join(".");
    let mut handles = Vec::new();

    for i in 0..20 {
        let base = if i % 2 == 0 {
            dir.path().to_path_buf()
        } else {
            alt_path.clone()
        };

        handles.push(tokio::spawn(async move {
            let store = WorklistStore::for_session(&base, "shared-chat").unwrap();
            handle_worklist_add(
                &store,
                &[NewEntry {
                    text: format!("concurrent-finding-{i}"),
                    tags: None,
                }],
                None,
            )
            .await
            .unwrap();
        }));
    }

    for handle in handles {
        handle.await.unwrap();
    }

    let final_store = WorklistStore::for_session(dir.path(), "shared-chat").unwrap();
    let read = handle_worklist_read(&final_store, &ReadInput::default())
        .await
        .unwrap();
    assert_eq!(read.entries.len(), 20);

    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join(".worklists"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
}
