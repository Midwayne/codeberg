#![cfg(unix)]

use codeberg_d::run_replay::settled_chunks;
use std::fs;
use std::os::unix::fs::symlink;
use tempfile::TempDir;

fn journal(status: &str, events: &str) -> TempDir {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".runs/chat/run");
    fs::create_dir_all(&dir).unwrap();

    let record = format!(r#"{{"id":"run","chatId":"chat","status":"{status}"}}"#);
    fs::write(dir.join("run.json"), record).unwrap();
    fs::write(dir.join("events.jsonl"), events).unwrap();
    home
}

#[test]
fn cursors_count_chunks_only_and_preserve_provider_json() {
    let chunk = r#"{"type":"data-result","data":18446744073709551616001}"#;
    let lines = format!(
        "{}\n{}\n{{\"kind\":\"chunk\",\"chunk\":{chunk}}}\n",
        r#"{"kind":"chunk","chunk":{"type":"start"}}"#,
        r#"{"kind":"tool","state":"completed","output":"λ"}"#
    );
    let home = journal("completed", &lines);
    let replay = |after| settled_chunks(home.path(), "chat", "run", after);

    let suffix = replay(1).unwrap();
    assert_eq!(suffix.len(), 1);
    assert_eq!(suffix[0].get(), chunk);
    assert!(replay(2).unwrap().is_empty());
    assert!(replay(3).is_err());
}

#[test]
fn declines_active_damaged_and_torn_records_even_before_the_cursor() {
    let chunk = r#"{"kind":"chunk","chunk":{"type":"finish"}}"#;
    for (status, events) in [
        ("running", format!("{chunk}\n")),
        ("unknown", format!("{chunk}\n")),
        ("completed", chunk.to_string()),
        ("interrupted", format!("{{\"kind\":\"chunk\"}}\n{chunk}\n")),
        ("failed", format!("{{\"kind\":\"unknown\"}}\n{chunk}\n")),
    ] {
        let home = journal(status, &events);
        assert!(settled_chunks(home.path(), "chat", "run", 1).is_err());

        let file = home.path().join(".runs/chat/run/events.jsonl");
        assert_eq!(fs::read_to_string(file).unwrap(), events);
    }
}

#[test]
fn rejects_missing_mismatched_and_linked_journals() {
    let home = journal("stopped", "");
    let dir = home.path().join(".runs/chat");
    let replay = |id| settled_chunks(home.path(), "chat", id, 0);

    assert!(replay("run").unwrap().is_empty());
    assert!(replay("missing").is_err());
    assert!(replay("../chat/run").is_err());

    fs::rename(dir.join("run"), dir.join("other")).unwrap();
    assert!(replay("other").is_err());

    symlink("other", dir.join("run")).unwrap();
    assert!(replay("run").is_err());
}

#[test]
fn rejects_a_checkpoint_with_invalid_bytes_beyond_the_read_limit() {
    let home = journal("completed", "");
    let path = home.path().join(".runs/chat/run/run.json");
    let mut checkpoint = fs::read(&path).unwrap();
    checkpoint.resize(32 * 1024 * 1024, b' ');
    checkpoint.push(b'!');
    fs::write(path, checkpoint).unwrap();

    assert!(settled_chunks(home.path(), "chat", "run", 0).is_err());
}
