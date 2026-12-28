use codeberg_d::session_search::Query;
#[cfg(unix)]
use codeberg_d::session_search::{json_search, sqlite_search, Scope};
#[cfg(unix)]
use rusqlite::Connection;
use serde_json::json;
#[cfg(unix)]
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::{fs, os::unix::fs::symlink};

#[test]
fn matches_only_conversation_text_and_preserves_the_original_message_index() {
    let query = Query::new("\u{feff}RÉSUMÉ σος\n").unwrap();
    let mut message = json!({"role":"assistant", "id":"", "parts":[
        {"type":"text", "text":"Some\t\nRésumé"},
        {"type":"reasoning","text":"secret"},
        {"type":"text", "text":"ΣΟΣ"}
    ]});

    let hit = query.message(&message, 7).unwrap();
    assert_eq!(
        hit,
        Some(json!({"messageId":"assistant-7","role":"assistant","snippet":"Some Résumé ΣΟΣ"}))
    );
    assert!(Query::new("secret")
        .unwrap()
        .message(&message, 7)
        .unwrap()
        .is_none());

    message["role"] = json!("system");
    assert!(query.message(&message, 7).unwrap().is_none());
    assert!(Query::new(" \t\u{feff}").is_none());
}

#[test]
fn uses_utf16_offsets_and_declines_a_window_bisecting_a_surrogate_pair() {
    let query = Query::new("match").unwrap();
    let prefix = "a".repeat(60);
    let text = format!("{prefix}🐾🐾MATCH{}", "b".repeat(96));
    let mut message = json!({"role":"user","id":"m","parts":[{"type":"text","text":text}]});
    let hit = query.message(&message, 0).unwrap().unwrap();
    assert_eq!(
        hit["snippet"],
        format!("…{}🐾🐾MATCH{}…", "a".repeat(51), "b".repeat(95))
    );

    message["parts"][0]["text"] = json!(format!("🐾{}match", "a".repeat(54)));
    assert!(query.message(&message, 0).is_err());
}

#[cfg(unix)]
#[test]
fn searches_spilled_text_without_opening_linked_tool_data() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let blobs = dir.join(".blobs/chat");
    fs::create_dir_all(&blobs).unwrap();

    let text = "synthetic conversational content";
    let digest = format!("{:x}", Sha256::digest(text));
    let tool = "a".repeat(64);
    fs::write(blobs.join(format!("{digest}.txt")), text).unwrap();
    symlink(dir, blobs.join(format!("{tool}.txt"))).unwrap();

    let record = json!({
        "id":"chat","title":"Synthetic title","updatedAt":4,
        "messages":[
            {"role":"user","id":"u","parts":[
                {"type":"text","text":{"$codebergBlob":digest}},
                {"type":"dynamic-tool","output":{"$codebergBlob":tool}}
            ]}
        ]
    });
    fs::write(dir.join("chat.json"), record.to_string()).unwrap();

    let hits = json_search(dir, "synthetic", Scope::All).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0]["role"], "title");
    assert_eq!(hits[1]["snippet"], text);
    assert_eq!(hits[1]["messageId"], "u");
}

#[cfg(unix)]
#[test]
fn sqlite_skips_unmatched_payloads_and_reads_matching_chats_in_order() {
    let home = tempfile::tempdir().unwrap();
    let db = Connection::open(home.path().join("sessions.sqlite")).unwrap();
    // Two-character searches use the worker's non-FTS branch.
    db.execute_batch(
        r#"CREATE TABLE chats(id TEXT PRIMARY KEY, meta TEXT, title TEXT, updated INTEGER);
           CREATE TABLE messages(chat TEXT, pos INTEGER, payload TEXT, folded TEXT);
           INSERT INTO chats VALUES
             ('a','{"id":"a","title":"A","updatedAt":1,"turns":1}', 'a', 1),
             ('b','{"id":"b","title":"XY","updatedAt":2,"turns":0}', 'xy', 2),
             ('c','{"id":"c","title":"C","updatedAt":3,"turns":1}', 'c', 3);
           INSERT INTO messages VALUES
             ('a',0,'{"role":"user","parts":[{"type":"text","text":"Xy"}]}','xy'),
             ('c',0,x'ff','other');"#,
    )
    .unwrap();

    let hits = sqlite_search(home.path(), "XY", Scope::All).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0]["role"], "title");
    assert_eq!(hits[0]["id"], "b");
    assert_eq!(hits[1]["snippet"], "Xy");
    assert_eq!(hits[1]["id"], "a");

    assert!(sqlite_search(home.path(), "ot", Scope::All).is_err());
    let pins = sqlite_search(home.path(), "ot", Scope::PinnedChats).unwrap();
    assert!(pins.is_empty());

    db.execute(
        "UPDATE chats SET meta=json_set(meta,'$.pinned',json('true')) WHERE id='c'",
        [],
    )
    .unwrap();
    let titles = sqlite_search(home.path(), "", Scope::PinnedChats).unwrap();
    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0]["snippet"], "C");
}

#[cfg(unix)]
#[test]
fn pinned_messages_skip_unpinned_blob_reads_and_keep_pin_ids_private() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let blobs = dir.join(".blobs/chat");
    fs::create_dir_all(&blobs).unwrap();

    let digest = "a".repeat(64);
    symlink(dir, blobs.join(format!("{digest}.txt"))).unwrap();
    let record = json!({
        "id":"chat", "title":"text", "updatedAt":5, "pinnedMessageIds":["kept"],
        "messages":[
            {"role":"user","id":"excluded","parts":[{"type":"text","text":{"$codebergBlob":digest}}]},
            {"role":"assistant","id":"kept","parts":[{"type":"text","text":"text"}]}
        ]
    });
    fs::write(dir.join("chat.json"), record.to_string()).unwrap();

    assert!(json_search(dir, "text", Scope::All).is_err());
    for raw in ["", "text"] {
        let hits = json_search(dir, raw, Scope::PinnedMessages).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["messageId"], "kept");
        assert!(hits[0].get("pinnedMessageIds").is_none());
    }

    let rows = codeberg_d::sidebar::json_rows(dir).unwrap();
    assert!(rows[0].get("pinnedMessageIds").is_none());
}
