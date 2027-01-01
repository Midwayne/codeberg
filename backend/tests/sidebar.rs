#![cfg(unix)]

use codeberg_d::sidebar::json_rows;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::MetadataExt;

#[test]
fn matches_node_sidebar_across_ties_missing_and_stale_metadata() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let meta = dir.join(".meta");
    fs::create_dir(&meta).unwrap();

    for (id, updated, flags) in [
        ("seed", 7, json!({"readAt":5,"respondedAt":5})),
        ("z", 9, json!({"pinned":true,"respondedAt":8,"readAt":7})),
        ("aa", 9, json!({"archived":true,"parentId":"seed"})),
        ("B", 9, json!({"respondedAt":8})),
        ("chat-2", 6, json!({"respondedAt":8,"readAt":9})),
    ] {
        let mut item = flags;
        item["id"] = json!(id);
        item["title"] = json!(format!("Résumé {id}"));
        item["updatedAt"] = json!(updated);
        let count = if id == "aa" { 0 } else { 5 };
        item["messages"] = Value::Array(
            (0..count)
                .map(|index| {
                    let role = if index % 2 == 0 { "user" } else { "assistant" };
                    json!({"role":role, "parts":[{"type":"text","text":"private"}]})
                })
                .collect(),
        );

        fs::write(dir.join(format!("{id}.json")), item.to_string()).unwrap();
    }
    fs::write(dir.join("broken.json"), "{").unwrap();
    fs::write(meta.join("aa.json"), "{").unwrap();
    fs::write(
        meta.join("z.json"),
        r#"{"version":"stale","meta":{"id":"z"}}"#,
    )
    .unwrap();

    let expected: Value = serde_json::from_str(include_str!("fixtures/sidebar-rows.json")).unwrap();
    assert_eq!(json_rows(dir).unwrap(), expected);
    assert_eq!(fs::read_dir(meta).unwrap().count(), 2);
}

#[test]
fn trusts_only_matching_version_and_identity_without_copying_messages() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let chat = dir.join("sample.json");
    let meta = dir.join(".meta");
    fs::create_dir(&meta).unwrap();
    fs::write(&chat, "unreadable").unwrap();

    let info = fs::metadata(&chat).unwrap();
    let nanos = i128::from(info.mtime()) * 1_000_000_000 + i128::from(info.mtime_nsec());
    let version = format!("{}:{}:{nanos}", info.ino(), info.size());
    let mut cached = json!({"version":version,"meta":{
        "id":"sample","title":"Current","updatedAt":1,"turns":2,"private":"secret"
    }});
    let path = meta.join("sample.json");
    fs::write(&path, cached.to_string()).unwrap();

    let rows = json_rows(dir).unwrap();
    assert_eq!(rows[0]["turns"], 2);
    assert!(rows[0].get("private").is_none());

    cached["meta"]["id"] = json!("other");
    fs::write(path, cached.to_string()).unwrap();
    assert_eq!(json_rows(dir).unwrap(), json!([]));
}

#[test]
fn orders_json_filename_ties_and_ignores_linked_transcripts_and_mixed_stores() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["a", "a-", "a_"] {
        let data = json!({"id":key,"updatedAt":10,"title":key,"messages":[]});
        fs::write(dir.path().join(format!("{key}.json")), data.to_string()).unwrap();
    }
    let other = tempfile::tempdir().unwrap();
    let outside = other.path().join("linked.json");
    fs::write(
        &outside,
        r#"{"id":"linked","title":"outside","messages":[],"updatedAt":7}"#,
    )
    .unwrap();
    std::os::unix::fs::symlink(outside, dir.path().join("linked.json")).unwrap();

    let rows = json_rows(dir.path()).unwrap();
    let ids: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a-", "a", "a_"]);

    fs::write(dir.path().join("sessions.sqlite"), "").unwrap();
    assert!(json_rows(dir.path()).is_err());
}
