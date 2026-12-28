#![cfg(unix)]

use codeberg_d::sidebar::sqlite_rows;
use rusqlite::{params, Connection};
use serde_json::json;
use std::fs;
use std::os::unix::fs::symlink;

#[test]
fn reads_sqlite_in_database_order_without_opening_message_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sessions.sqlite");
    assert!(sqlite_rows(dir.path()).is_err());
    assert!(!path.exists());

    let database = Connection::open(&path).unwrap();
    database
        .execute_batch(
            "CREATE TABLE chats(id TEXT PRIMARY KEY, meta TEXT NOT NULL, updated INTEGER NOT NULL)",
        )
        .unwrap();
    for (id, updated) in [("a-", 8), ("a", 8), ("b", 12)] {
        let meta = json!({
            "id":id, "updatedAt":updated, "title":id,"turns":4,
            "respondedAt":5,"readAt":1,"pinned":true,"private":"hidden"
        });
        database
            .execute(
                "INSERT INTO chats VALUES (?,?,?)",
                params![id, meta.to_string(), updated],
            )
            .unwrap();
    }

    let before = fs::read(&path).unwrap();
    let rows = sqlite_rows(dir.path()).unwrap();
    assert_eq!(
        rows[0],
        json!({"id":"b", "title":"b", "updatedAt":12, "turns":4,
        "unread":true,"archived":false,"pinned":true})
    );
    assert_eq!(rows[1]["id"], "a");
    assert_eq!(rows[2]["id"], "a-");
    assert_eq!(fs::read(&path).unwrap(), before);

    fs::write(dir.path().join("a.json"), "{}").unwrap();
    assert!(sqlite_rows(dir.path()).is_err());

    let other = tempfile::tempdir().unwrap();
    symlink(path, other.path().join("sessions.sqlite")).unwrap();
    assert!(sqlite_rows(other.path()).is_err());
}
