#![cfg(unix)]

use codeberg_d::session_page::{json_page, sqlite_page};
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use std::os::unix::fs::symlink;

#[test]
fn skips_unselected_deep_messages_and_keeps_fields_after_the_array() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let deep = format!("{}0{}", "[".repeat(160), "]".repeat(160));
    let raw = format!(
        r#"{{"id":"a-B_1","messages":[{deep},{{"text":"λ"}},{deep}],"extra":[false,null]}}"#
    );
    fs::write(dir.join("a-B_1.json"), raw).unwrap();

    let page = json_page(dir, "a-B_1", 1, 1).unwrap();
    assert_eq!(
        page,
        json!({"id":"a-B_1","messages":[{"text":"λ"}],"extra":[false,null]})
    );

    assert!(json_page(dir, "a-B_1", 0, 1).is_err());
    assert_eq!(
        json_page(dir, "a-B_1", u64::MAX, 1).unwrap()["messages"],
        json!([])
    );
}

#[test]
fn rejects_untrusted_paths_mixed_stores_and_damaged_records() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("store");
    fs::create_dir(&dir).unwrap();

    let chat = dir.join("seed.json");
    for raw in [
        r#"{"id":"other","messages":[]}"#,
        r#"{"id":"seed"}"#,
        r#"{"id":"seed","messages":[1,2,]}"#,
        r#"{"id":"seed","messages":[],"messages":[]}"#,
        r#"{"id":"seed","messages":[]}true"#,
    ] {
        fs::write(&chat, raw).unwrap();
        assert!(json_page(&dir, "seed", 0, 1).is_err(), "{raw}");
    }

    for id in ["../escape", "bad.name", "", &"x".repeat(65)] {
        fs::write(
            dir.join(format!("{id}.json")),
            json!({"id":id,"messages":[]}).to_string(),
        )
        .unwrap();
        assert!(json_page(&dir, id, 0, 1).is_err());
    }

    fs::write(&chat, r#"{"id":"seed","messages":[]}"#).unwrap();
    symlink(&dir, home.path().join("alias")).unwrap();
    assert!(json_page(&home.path().join("alias"), "seed", 0, 1).is_err());

    assert!(json_page(&dir, "seed", 0, 0).is_err());
    let target = home.path().join("outside");
    fs::rename(&chat, &target).unwrap();
    symlink(&target, &chat).unwrap();
    assert!(json_page(&dir, "seed", 0, 1).is_err());

    fs::write(dir.join("local.json"), r#"{"id":"local","messages":[]}"#).unwrap();
    fs::write(dir.join("sessions.sqlite"), "").unwrap();
    assert!(json_page(&dir, "local", 0, 1).is_err());
}

#[test]
fn sqlite_reads_only_the_selected_payloads_and_omits_internal_turns() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let path = dir.join("sessions.sqlite");
    assert!(sqlite_page(dir, "chat", 0, 1).is_err());
    assert!(!path.exists());

    let db = Connection::open(&path).unwrap();
    // Invalid text outside the selected range makes accidental full reads fail.
    db.execute_batch(
        r#"CREATE TABLE chats(id TEXT PRIMARY KEY, meta TEXT);
           CREATE TABLE messages(chat TEXT, pos INTEGER, payload TEXT);
           INSERT INTO chats VALUES ('chat', '{"id":"chat","turns":3,"pinned":true}');
           INSERT INTO chats VALUES ('wrong', '{"id":"chat"}');
           INSERT INTO messages VALUES ('chat', 0, x'ff');
           INSERT INTO messages VALUES ('chat', 3, x'ff');
           INSERT INTO messages VALUES ('other', 1, x'ff');
           INSERT INTO messages VALUES ('chat', 2, '{"text":"β"}');
           INSERT INTO messages VALUES ('chat', 1, '{"text":"α"}');"#,
    )
    .unwrap();

    let page = sqlite_page(dir, "chat", 1, 2).unwrap();
    assert_eq!(
        page,
        json!({"id":"chat","pinned":true,"messages":[{"text":"α"},{"text":"β"}]})
    );
    assert!(sqlite_page(dir, "chat", 0, 1).is_err());
    assert!(sqlite_page(dir, "wrong", 0, 1).is_err());
    assert!(sqlite_page(dir, "absent", 0, 1).is_err());
}

#[test]
fn rejects_linked_blob_components_only_when_selected() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let foreign = dir.join("other");
    fs::create_dir_all(foreign.join("chat")).unwrap();
    let digest = "a".repeat(64);
    let name = format!("{digest}.txt");
    let target = foreign.join("chat").join(&name);
    fs::write(&target, "other project").unwrap();

    let chat = json!({"id":"chat","messages":[
        {"parts":[{"url":{"$codebergBlob":digest}}]},
        {"parts":[{"text":"safe"}]}
    ]});
    fs::write(dir.join("chat.json"), chat.to_string()).unwrap();
    let blobs = dir.join(".blobs");
    symlink(&foreign, &blobs).unwrap();

    let page = json_page(dir, "chat", 1, 1).unwrap();
    assert_eq!(page["messages"], json!([chat["messages"][1]]));
    assert!(json_page(dir, "chat", 0, 1).is_err());

    fs::remove_file(&blobs).unwrap();
    fs::create_dir(&blobs).unwrap();
    let folder = blobs.join("chat");
    symlink(foreign.join("chat"), &folder).unwrap();
    assert!(json_page(dir, "chat", 0, 1).is_err());

    fs::remove_file(&folder).unwrap();
    fs::create_dir(&folder).unwrap();
    symlink(target, folder.join(name)).unwrap();
    assert!(json_page(dir, "chat", 0, 1).is_err());
}
