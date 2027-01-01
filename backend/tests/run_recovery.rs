#![cfg(unix)]

use codeberg_d::run_replay::{recover_run, settled_chunks};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use tempfile::TempDir;

const RESTART_ERROR: &str = "Server restarted. Saved tool outcomes are preserved; unfinished calls have uncertain outcomes. Start a new search to continue.";
const INTERRUPTED_CALL: &str = "Search interrupted. This call has no delivered result; inspect the saved run outcomes before retrying.";

fn seed_run(record: Value, events: &[u8]) -> TempDir {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".runs/chat/run");

    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("run.json"), serde_json::to_vec(&record).unwrap()).unwrap();
    fs::write(dir.join("events.jsonl"), events).unwrap();

    home
}

fn chunk_lines(chunks: &[Value]) -> Vec<u8> {
    let mut out = Vec::new();

    for chunk in chunks {
        let entry = json!({ "kind": "chunk", "chunk": chunk });
        out.extend_from_slice(serde_json::to_string(&entry).unwrap().as_bytes());
        out.push(b'\n');
    }

    out
}

#[test]
fn settles_open_tools_text_reasoning_and_preserves_checkpoint_fields() {
    let initial = json!({
        "id": "run",
        "chatId": "chat",
        "requestId": "req-1",
        "fingerprint": "a".repeat(64),
        "status": "running",
        "createdAt": 100,
        "messageRefs": ["b".repeat(64)],
        "trigger": "submit-message",
    });
    let events = chunk_lines(&[
        json!({ "type": "start", "messageId": "answer" }),
        json!({ "type": "tool-input-start", "toolCallId": "c1", "toolName": "grep" }),
        json!({ "type": "tool-input-available", "toolCallId": "c2", "toolName": "read_file", "input": {}, "dynamic": true }),
        json!({ "type": "tool-input-available", "toolCallId": "c3", "toolName": "search", "input": {} }),
        json!({ "type": "tool-output-available", "toolCallId": "c3", "output": { "ok": true } }),
        json!({ "type": "reasoning-start", "id": "r1" }),
        json!({ "type": "text-start", "id": "t1" }),
        json!({ "type": "text-delta", "id": "t1", "delta": "partial" }),
    ]);

    let home = seed_run(initial, &events);
    let recovered = recover_run(home.path(), "chat", "run", 250).unwrap();

    assert!(recovered.modified);
    assert_eq!(recovered.status, "interrupted");
    assert_eq!(recovered.finished_at, Some(250));
    assert_eq!(recovered.error.as_deref(), Some(RESTART_ERROR));

    let tail = &recovered.chunks[8..];
    assert_eq!(
        tail,
        &[
            json!({
                "type": "tool-input-error",
                "toolCallId": "c1",
                "toolName": "grep",
                "input": null,
                "errorText": INTERRUPTED_CALL,
                "dynamic": true,
            }),
            json!({
                "type": "tool-output-error",
                "toolCallId": "c2",
                "errorText": INTERRUPTED_CALL,
                "dynamic": true,
            }),
            json!({ "type": "reasoning-end", "id": "r1" }),
            json!({ "type": "text-end", "id": "t1" }),
            json!({ "type": "error", "errorText": RESTART_ERROR }),
        ]
    );

    let checkpoint: Value =
        serde_json::from_slice(&fs::read(home.path().join(".runs/chat/run/run.json")).unwrap())
            .unwrap();
    assert_eq!(checkpoint["status"], "interrupted");
    assert_eq!(checkpoint["finishedAt"], 250);
    assert_eq!(checkpoint["requestId"], "req-1");
    assert_eq!(checkpoint["trigger"], "submit-message");
    assert_eq!(checkpoint["createdAt"], 100);

    let replayed = settled_chunks(home.path(), "chat", "run", 0).unwrap();
    assert_eq!(replayed.len(), recovered.chunks.len());
}

#[test]
fn salvages_subagent_progress_and_restores_full_reports_from_earlier_snapshots() {
    let full = "x".repeat(600);
    let preview = format!("{}…", &full[..280]);
    let initial = json!({
        "id": "run",
        "chatId": "chat",
        "status": "running",
        "createdAt": 1,
    });

    let events = chunk_lines(&[
        json!({ "type": "tool-input-available", "toolCallId": "fan", "toolName": "run_subagents", "input": {} }),
        json!({
            "type": "tool-output-available",
            "toolCallId": "fan",
            "preliminary": true,
            "output": {
                "results": [
                    { "agent_id": "sa_1", "description": "a", "agent_type": "explorer", "status": "completed", "tool_calls": 1, "report": full },
                    { "agent_id": "sa_2", "description": "b", "agent_type": "explorer", "status": "running", "tool_calls": 0, "activity": "grep", "started_at": 10 },
                ]
            }
        }),
        json!({
            "type": "tool-output-available",
            "toolCallId": "fan",
            "preliminary": true,
            "output": {
                "results": [
                    { "agent_id": "sa_1", "description": "a", "agent_type": "explorer", "status": "completed", "tool_calls": 1, "report": preview, "report_truncated": true },
                    { "agent_id": "sa_2", "description": "b", "agent_type": "explorer", "status": "queued", "tool_calls": 0, "started_at": 10 },
                ]
            }
        }),
        json!({ "type": "tool-input-available", "toolCallId": "other", "toolName": "custom_stream", "input": {} }),
        json!({ "type": "tool-output-available", "toolCallId": "other", "preliminary": true, "output": { "done": 1 } }),
    ]);

    let home = seed_run(initial, &events);
    let recovered = recover_run(home.path(), "chat", "run", 2).unwrap();

    let salvaged = &recovered.chunks[5];
    assert_eq!(salvaged["type"], "tool-output-available");
    assert_eq!(salvaged["toolCallId"], "fan");
    assert!(salvaged.get("preliminary").is_none());
    assert!(salvaged.get("dynamic").is_none());
    assert_eq!(
        salvaged["output"]["results"],
        json!([
            { "agent_id": "sa_1", "description": "a", "agent_type": "explorer", "status": "completed", "tool_calls": 1, "report": full },
            { "agent_id": "sa_2", "description": "b", "agent_type": "explorer", "status": "failed", "tool_calls": 0, "error": "Interrupted before it finished." },
        ])
    );

    let unknown_stream = &recovered.chunks[6];
    assert_eq!(
        unknown_stream,
        &json!({
            "type": "tool-output-error",
            "toolCallId": "other",
            "errorText": INTERRUPTED_CALL,
        })
    );
}

#[test]
fn suppresses_duplicate_restart_notice_while_preserving_provider_errors() {
    let initial = json!({ "id": "run", "chatId": "chat", "status": "running", "createdAt": 1 });
    let provider = json!({ "type": "error", "errorText": "provider unavailable" });
    let home = seed_run(
        initial.clone(),
        &chunk_lines(std::slice::from_ref(&provider)),
    );

    let checkpoint_path = home.path().join(".runs/chat/run/run.json");
    let pending_checkpoint = fs::read(&checkpoint_path).unwrap();

    let first = recover_run(home.path(), "chat", "run", 10).unwrap();
    assert_eq!(
        first.chunks,
        vec![
            provider,
            json!({ "type": "error", "errorText": RESTART_ERROR })
        ]
    );

    let settled_events = fs::read(home.path().join(".runs/chat/run/events.jsonl")).unwrap();

    // Simulate a second crash after events synced but before run.json was replaced.
    fs::write(&checkpoint_path, pending_checkpoint).unwrap();

    let second = recover_run(home.path(), "chat", "run", 20).unwrap();
    assert_eq!(second.chunks, first.chunks);
    assert_eq!(
        fs::read(home.path().join(".runs/chat/run/events.jsonl")).unwrap(),
        settled_events
    );
}

#[test]
fn quarantines_torn_utf8_tail_verifies_external_payloads_and_honors_lock() {
    let payload = br#"{"body":"hello"}"#;
    let digest = format!("{:x}", Sha256::digest(payload));
    let tool = format!(
        r#"{{"kind":"tool","name":"grep","id":"1","state":"completed","outputRef":"{digest}"}}"#
    );
    let text_start = r#"{"kind":"chunk","chunk":{"type":"text-start","id":"t"}}"#;
    let complete = format!("{tool}\n{text_start}\n");

    let mut torn = complete.as_bytes().to_vec();
    let broken = "{\"kind\":\"chunk\",\"chunk\":{\"delta\":\"🔎".as_bytes();
    torn.extend_from_slice(&broken[..broken.len() - 1]);

    let initial = json!({ "id": "run", "chatId": "chat", "status": "running", "createdAt": 1 });
    let home = seed_run(initial, &torn);
    let outputs = home.path().join(".runs/chat/run/.outputs");
    fs::create_dir(&outputs).unwrap();
    fs::write(outputs.join(&digest), b"{}").unwrap();

    // Contending lock must refuse before modifying anything.
    let holder = File::open(home.path()).unwrap();
    holder.try_lock().unwrap();
    assert_eq!(
        recover_run(home.path(), "chat", "run", 5)
            .unwrap_err()
            .kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(
        fs::read(home.path().join(".runs/chat/run/events.jsonl")).unwrap(),
        torn
    );
    drop(holder);

    // Damaged payload rejects recovery after quarantining the torn tail, leaving run.json pending.
    assert!(recover_run(home.path(), "chat", "run", 5).is_err());
    assert_eq!(
        fs::read(home.path().join(".runs/chat/run/events.jsonl")).unwrap(),
        complete.as_bytes()
    );

    // Restoring valid payload allows recovery to finish.
    fs::write(outputs.join(&digest), payload).unwrap();
    let recovered = recover_run(home.path(), "chat", "run", 5).unwrap();
    assert!(recovered.modified);
    assert_eq!(recovered.chunks.len(), 3);

    // Already settled journals are left untouched.
    let repeated = recover_run(home.path(), "chat", "run", 99).unwrap();
    assert!(!repeated.modified);
    assert_eq!(repeated.finished_at, Some(5));
}

#[test]
fn rejects_symlinks_and_missing_or_invalid_identifiers() {
    let initial = json!({ "id": "run", "chatId": "chat", "status": "running", "createdAt": 1 });
    let home = seed_run(initial, b"");
    let chat_dir = home.path().join(".runs/chat");

    assert!(recover_run(home.path(), "../chat", "run", 1).is_err());
    assert!(recover_run(home.path(), "chat", "missing", 1).is_err());

    fs::rename(chat_dir.join("run"), chat_dir.join("other")).unwrap();
    assert!(recover_run(home.path(), "chat", "other", 1).is_err());

    symlink("other", chat_dir.join("run")).unwrap();
    assert!(recover_run(home.path(), "chat", "run", 1).is_err());
}
