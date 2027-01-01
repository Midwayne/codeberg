#![cfg(unix)]

use codeberg_d::sidebar::{json_recovery, sqlite_recovery};
use rusqlite::{params, Connection};
use serde_json::json;
use std::fs;
use std::os::unix::fs::{symlink, MetadataExt};

#[test]
fn skips_only_the_current_snapshot_with_a_matching_saved_run() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let cache = dir.join(".meta");
    fs::create_dir(&cache).unwrap();

    let chat = dir.join("chat.json");
    let saved = cache.join("chat.json");
    let record = json!({
        "id":"chat","title":"Fixture","updatedAt":1,"messages":[],
        "serverRunId":"run"
    });
    fs::write(&chat, record.to_string()).unwrap();

    let pending = || json_recovery(dir).unwrap();
    let expected = vec![("chat".to_owned(), "run".to_owned())];
    assert_eq!(pending(), expected);

    let info = chat.metadata().unwrap();
    let version = format!(
        "{}:{}:{}",
        info.ino(),
        info.size(),
        info.mtime() * 1_000_000_000 + info.mtime_nsec()
    );
    let mut meta = record.clone();
    meta["turns"] = json!(0);
    let mut marker = json!({"version":version,"savedRunId":"different","meta":meta});

    fs::write(&saved, marker.to_string()).unwrap();
    assert_eq!(pending(), expected);

    marker["savedRunId"] = json!("run");
    fs::write(&saved, marker.to_string()).unwrap();
    assert!(pending().is_empty());

    let replacement = dir.join("next");
    fs::write(&replacement, record.to_string()).unwrap();
    fs::rename(replacement, chat).unwrap();
    assert_eq!(pending(), expected);
}

#[test]
fn refuses_invalid_run_paths_instead_of_treating_them_as_recovered() {
    let home = tempfile::tempdir().unwrap();
    let record =
        json!({"id":"chat","title":"x","updatedAt":1,"messages":[],"serverRunId":"bad/id"});
    fs::write(home.path().join("chat.json"), record.to_string()).unwrap();
    assert!(json_recovery(home.path()).is_err());
}

#[test]
fn sqlite_checks_linked_runs_without_trusting_json_saved_markers() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let db = Connection::open(root.join("sessions.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE chats(id TEXT PRIMARY KEY, meta TEXT NOT NULL, updated INTEGER NOT NULL)",
    )
    .unwrap();

    for id in ["b", "a", "unlinked"] {
        let mut meta = json!({"id":id,"title":id,"updatedAt":1,"turns":0});
        if id != "unlinked" {
            meta["serverRunId"] = json!("job");
            meta["savedRunId"] = json!("job");
        }
        db.execute(
            "INSERT INTO chats VALUES (?,?,1)",
            params![id, meta.to_string()],
        )
        .unwrap();
    }
    drop(db);

    let expected = vec![
        ("a".to_owned(), "job".to_owned()),
        ("b".to_owned(), "job".to_owned()),
    ];
    assert_eq!(sqlite_recovery(root).unwrap(), expected);

    fs::write(root.join("extra.json"), "{}").unwrap();
    assert!(sqlite_recovery(root).is_err());
}

#[test]
fn offline_wal_snapshot_remains_untouched_and_pending_sidecars_block_selection() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("snapshot ?#% λ");
    fs::create_dir(&dir).unwrap();
    let db = Connection::open(dir.join("sessions.sqlite")).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE chats(id TEXT PRIMARY KEY, meta TEXT, updated INTEGER)").unwrap();
    drop(db);

    assert!(sqlite_recovery(&dir).unwrap().is_empty());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

    fs::write(dir.join("sessions.sqlite-wal"), b"pending").unwrap();
    assert!(sqlite_recovery(&dir).is_err());
}

#[test]
fn sqlite_recovery_allows_symlinked_ancestor_but_rejects_symlinked_store_or_file() {
    let home = tempfile::tempdir().unwrap();
    let real = home.path().join("real");
    let store = real.join("store");
    let alias = home.path().join("alias");
    fs::create_dir_all(&store).unwrap();
    symlink(&real, &alias).unwrap();

    let db = Connection::open(store.join("sessions.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE chats(id TEXT PRIMARY KEY, meta TEXT NOT NULL, updated INTEGER NOT NULL)",
    )
    .unwrap();
    drop(db);

    assert!(sqlite_recovery(&alias.join("store")).unwrap().is_empty());

    let store_link = home.path().join("store-link");
    symlink(&store, &store_link).unwrap();
    assert!(sqlite_recovery(&store_link).is_err());

    let file_link_dir = home.path().join("file-link-store");
    fs::create_dir(&file_link_dir).unwrap();
    symlink(
        store.join("sessions.sqlite"),
        file_link_dir.join("sessions.sqlite"),
    )
    .unwrap();
    assert!(sqlite_recovery(&file_link_dir).is_err());
}
