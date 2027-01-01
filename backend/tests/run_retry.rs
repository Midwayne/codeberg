#![cfg(unix)]

use codeberg_d::run_replay::{compare_retry, retry_chunks, settled_chunks, RetryIdentity};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::ErrorKind;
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

#[test]
fn recovery_blocks_retry_and_cursor_reads_until_release() {
    let home = fixture("completed", "request");
    let id = format!("{:x}", Sha256::digest("chat:request"));
    let run = &id[..32];
    let replay = || settled_chunks(home.path(), "chat", run, 0);
    let retry = || compare_retry(home.path(), "chat", "request", SENT);

    let recovery = fs::File::open(home.path()).unwrap();
    recovery.try_lock().unwrap();

    let resume = retry_chunks(home.path(), "chat", "request", SENT, 0);
    assert_eq!(resume.unwrap_err().kind(), ErrorKind::WouldBlock);
    assert_eq!(retry().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert_eq!(replay().unwrap_err().kind(), ErrorKind::WouldBlock);

    drop(recovery);
    assert_eq!(retry().unwrap(), RetryIdentity::Same);
    assert_eq!(replay().unwrap_err().kind(), ErrorKind::NotFound);
}

#[test]
fn retry_conflict_never_reads_the_journal_or_returns_events() {
    let home = fixture("completed", "request");
    let resume = |sent: &str| retry_chunks(home.path(), "chat", "request", sent, 0);

    assert!(resume("different").unwrap().is_none());
    assert_eq!(resume(SENT).unwrap_err().kind(), ErrorKind::NotFound);
}
