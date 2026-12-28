#![cfg(unix)]

use codeberg_d::session_page::json_page;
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
