#![cfg(unix)]

use codeberg_d::sidebar::json_recovery;
use serde_json::json;
use std::fs;
use std::os::unix::fs::MetadataExt;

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
