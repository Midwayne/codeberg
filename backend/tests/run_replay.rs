#![cfg(unix)]

use codeberg_d::run_replay::settled_chunks;
use sha2::{Digest, Sha256};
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

fn referenced_run(payload: &[u8]) -> (TempDir, std::path::PathBuf) {
    let digest = format!("{:x}", Sha256::digest(payload));
    let tool = format!(r#"{{"kind":"tool","state":"completed","outputRef":"{digest}"}}"#);
    let chunk = r#"{"kind":"chunk","chunk":{"type":"finish"}}"#;
    let home = journal("completed", &format!("{tool}\n{chunk}\n"));
    let folder = home.path().join(".runs/chat/run/.outputs");
    fs::create_dir(&folder).unwrap();

    let path = folder.join(digest);
    fs::write(&path, payload).unwrap();
    (home, path)
}

#[test]
fn checks_external_results_even_before_the_cursor() {
    let original = br#"{"value":1}"#;
    let (home, path) = referenced_run(original);
    let replay = || settled_chunks(home.path(), "chat", "run", 1);

    assert!(replay().unwrap().is_empty());

    fs::write(&path, b"{}").unwrap();
    assert!(replay().is_err());

    let elsewhere = home.path().join("outside");
    fs::write(&elsewhere, original).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(replay().is_err());

    symlink(elsewhere, path).unwrap();
    assert!(replay().is_err());
}

#[test]
fn rejects_invalid_references_and_malformed_content_even_with_a_matching_digest() {
    let (home, _) = referenced_run(b"not json");
    assert!(settled_chunks(home.path(), "chat", "run", 0).is_err());

    for reference in ["null", "42", r#""short""#] {
        let line = format!("{{\"kind\":\"tool\",\"outputRef\":{reference}}}\n");
        let home = journal("completed", &line);
        assert!(settled_chunks(home.path(), "chat", "run", 0).is_err());
    }
}

#[test]
fn charges_repeated_references_against_the_expanded_limit() {
    let value = format!(r#""{}""#, "x".repeat(1024 * 1024));
    let (home, _) = referenced_run(value.as_bytes());
    let journal = home.path().join(".runs/chat/run/events.jsonl");
    let lines = fs::read_to_string(&journal).unwrap();

    fs::write(journal, lines.repeat(32)).unwrap();

    assert!(settled_chunks(home.path(), "chat", "run", 0).is_err());
}
