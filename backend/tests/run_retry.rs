#![cfg(unix)]

use codeberg_d::run_replay::{compare_retry, RetryIdentity};
use sha2::{Digest, Sha256};
use std::fs;
use tempfile::TempDir;

const SENT: &str = r#"[[{"id":"u","role":"user","parts":[]}],null,["u"]]"#;

fn fixture(status: &str, request: &str) -> TempDir {
    let home = tempfile::tempdir().unwrap();
    let id = format!("{:x}", Sha256::digest("chat:request"))[..32].to_owned();
    let directory = home.path().join(".runs/chat").join(&id);
    fs::create_dir_all(&directory).unwrap();

    let checkpoint = serde_json::json!({
        "chatId":"chat",
        "id":id,
        "requestId":request,
        "status":status,
        "fingerprint":format!("{:x}",Sha256::digest(SENT)),
    });

    fs::write(directory.join("run.json"), checkpoint.to_string()).unwrap();
    home
}

#[test]
fn compares_the_exact_sent_bytes_before_rebuilding_history() {
    let home = fixture("completed", "request");
    let compare = |sent: &str| compare_retry(home.path(), "chat", "request", sent).unwrap();

    assert_eq!(compare(SENT), RetryIdentity::Same);
    assert_eq!(
        compare(&SENT.replace("null", "\"regenerate-message\"")),
        RetryIdentity::Conflict
    );
    assert_eq!(
        compare(&SENT.replace(",[\"u\"]", "")),
        RetryIdentity::Conflict
    );
}

#[test]
fn missing_active_and_mismatched_checkpoints_cannot_decide_a_retry() {
    for (status, id) in [("running", "request"), ("completed", "other")] {
        let home = fixture(status, id);
        assert!(compare_retry(home.path(), "chat", "request", SENT).is_err());
        assert!(compare_retry(home.path(), "chat", "missing", SENT).is_err());
    }
}
