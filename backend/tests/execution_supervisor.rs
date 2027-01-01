#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use codeberg_d::execution::{
    ExecutionConfig, ExecutionError, ExecutionSupervisor, TurnEvent, TurnRequest, TurnStatus,
};
use serde_json::json;
use tokio::io::{duplex, AsyncWriteExt, BufReader};
use tokio::time::{sleep, timeout};

const TEST_TIMEOUT: Duration = Duration::from_secs(15);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("backend dir has repo parent")
        .to_path_buf()
}

fn node_bin() -> PathBuf {
    let output = Command::new("which")
        .arg("node")
        .output()
        .expect("locate node binary");

    assert!(output.status.success(), "node must be installed on PATH");
    PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
}

fn execution_bundle() -> PathBuf {
    let bundle = repo_root().join("agent/dist/execution.js");
    assert!(
        bundle.exists(),
        "missing built execution bundle at {}; run npm run build --prefix agent",
        bundle.display()
    );

    bundle
}

fn demo_config(home: &Path, idle_timeout: Duration, max_restarts: usize) -> ExecutionConfig {
    let mut config = ExecutionConfig::new(node_bin(), execution_bundle(), home.to_path_buf());
    config.idle_timeout = idle_timeout;
    config.startup_timeout = Duration::from_secs(10);
    config.shutdown_timeout = Duration::from_secs(5);
    config.max_restarts = max_restarts;
    config.max_concurrency = 4;
    config.demo_mode = true;
    config
        .extra_env
        .push(("CODEBERG_DEMO_DELAY_MS".to_string(), "0".to_string()));

    config
}

fn user_messages(text: &str) -> Vec<serde_json::Value> {
    vec![json!({
        "id": "m-1",
        "role": "user",
        "parts": [{ "type": "text", "text": text }]
    })]
}

async fn collect_events(
    handle: &mut codeberg_d::execution::TurnHandle,
) -> Result<Vec<TurnEvent>, ExecutionError> {
    let mut events = Vec::new();

    while let Some(item) = handle.next().await {
        let event = item?;
        let is_end = matches!(event, TurnEvent::End { .. });
        events.push(event);

        if is_end {
            break;
        }
    }

    Ok(events)
}

fn process_exists(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[tokio::test]
async fn protocol_rejects_oversized_and_malformed_frames_without_leaking_secrets() {
    use codeberg_d::execution::protocol::{read_frame, read_ready, sanitize_error_text};

    let (mut writer, reader) = duplex(1024);
    writer.write_all(&[b'a'; 200]).await.unwrap();

    let err = read_frame(&mut BufReader::new(reader), 64)
        .await
        .unwrap_err();
    assert!(matches!(err, ExecutionError::FrameTooLarge));

    let bad = b"{\"version\":1,\"type\":\"ready\",\"secret\":\"sk-ant-secret123456789\"}\n";
    let mut bad_slice = &bad[..];
    read_ready(&mut bad_slice, 1024, Duration::from_secs(1))
        .await
        .unwrap();

    let malformed = b"Bearer topsecret_token_999 malformed\n";
    let err = read_frame(&mut &malformed[..], 1024).await.unwrap_err();
    assert!(matches!(err, ExecutionError::InvalidFrame));
    assert!(!err.to_string().contains("topsecret_token_999"));

    let cleaned = sanitize_error_text("Authorization: Bearer tok_abc1234567 sk-live-secret99999");
    assert!(!cleaned.contains("tok_abc1234567"));
    assert!(!cleaned.contains("sk-live-secret99999"));
}

#[tokio::test]
async fn lazy_start_concurrent_first_callers_share_one_pid_and_warm_reuse_streams_full_events() {
    let home = tempfile::tempdir().unwrap();
    let config = demo_config(home.path(), Duration::from_secs(60), 2);
    let supervisor = Arc::new(ExecutionSupervisor::new(config));

    // Lazy start: zero Node process spawned before the first turn.
    assert_eq!(supervisor.snapshot().worker_pid, None);
    assert_eq!(supervisor.snapshot().active_turns, 0);

    // Three concurrent first callers must share one startup and observe one PID.
    let s1 = Arc::clone(&supervisor);
    let s2 = Arc::clone(&supervisor);
    let s3 = Arc::clone(&supervisor);

    let (r1, r2, r3) = timeout(TEST_TIMEOUT, async move {
        tokio::join!(
            s1.start_turn(TurnRequest::production(
                "p-1111111111111111",
                "chat-1",
                "run-1",
                user_messages("chunk"),
            )),
            s2.start_turn(TurnRequest::production(
                "p-1111111111111111",
                "chat-2",
                "run-2",
                user_messages("plain"),
            )),
            s3.start_turn(TurnRequest::task(json!({
                "kind": "title",
                "messages": user_messages("Inspect chunk indexer"),
            }))),
        )
    })
    .await
    .unwrap();

    let mut h1 = r1.unwrap();
    let mut h2 = r2.unwrap();
    let mut h3 = r3.unwrap();

    let pid = h1.worker_pid();
    assert_eq!(pid, h2.worker_pid());
    assert_eq!(pid, h3.worker_pid());
    assert_eq!(supervisor.snapshot().worker_pid, Some(pid));

    let (e1, e2, e3) = timeout(TEST_TIMEOUT, async {
        tokio::join!(
            collect_events(&mut h1),
            collect_events(&mut h2),
            collect_events(&mut h3),
        )
    })
    .await
    .unwrap();

    let e1 = e1.unwrap();
    let e2 = e2.unwrap();
    let e3 = e3.unwrap();

    assert!(e1.iter().any(|e| matches!(e, TurnEvent::Chunk(_))));
    assert!(e1.iter().any(|e| matches!(e, TurnEvent::Tool(_))));
    assert!(e1.iter().any(|e| matches!(e, TurnEvent::Usage(_))));
    assert!(matches!(
        e1.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));
    assert!(matches!(
        e2.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));
    assert!(matches!(
        e3.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));

    // Warm reuse: next turn reuses the exact same PID.
    let mut h4 = supervisor
        .start_turn(TurnRequest::prompt("plain"))
        .await
        .unwrap();
    assert_eq!(h4.worker_pid(), pid);
    let e4 = timeout(TEST_TIMEOUT, collect_events(&mut h4))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        e4.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));

    supervisor.shutdown().await.unwrap();
    assert_eq!(supervisor.snapshot().worker_pid, None);
}

#[tokio::test]
async fn cancel_stops_only_target_turn_while_sibling_completes() {
    let home = tempfile::tempdir().unwrap();
    let mut config = demo_config(home.path(), Duration::from_secs(60), 1);
    config.extra_env = vec![("CODEBERG_DEMO_DELAY_MS".to_string(), "15".to_string())];
    let supervisor = ExecutionSupervisor::new(config);

    let mut slow = supervisor
        .start_turn(TurnRequest::production(
            "p-1111111111111111",
            "chat-slow",
            "run-slow",
            user_messages("think"),
        ))
        .await
        .unwrap();

    let mut fast = supervisor
        .start_turn(TurnRequest::production(
            "p-1111111111111111",
            "chat-fast",
            "run-fast",
            user_messages("plain"),
        ))
        .await
        .unwrap();

    assert_eq!(slow.worker_pid(), fast.worker_pid());

    sleep(Duration::from_millis(60)).await;
    slow.cancel().await.unwrap();

    let (slow_events, fast_events) = timeout(TEST_TIMEOUT, async {
        tokio::join!(collect_events(&mut slow), collect_events(&mut fast))
    })
    .await
    .unwrap();

    assert!(matches!(
        slow_events.unwrap().last(),
        Some(TurnEvent::End {
            status: TurnStatus::Cancelled,
            ..
        })
    ));
    assert!(matches!(
        fast_events.unwrap().last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));

    supervisor.shutdown().await.unwrap();
}

#[tokio::test]
async fn crash_fails_admitted_turn_without_replay_and_enforces_restart_bound() {
    let home = tempfile::tempdir().unwrap();
    let mut config = demo_config(home.path(), Duration::from_secs(60), 1);
    config.extra_env = vec![("CODEBERG_DEMO_DELAY_MS".to_string(), "25".to_string())];
    let supervisor = ExecutionSupervisor::new(config);

    let mut first = supervisor
        .start_turn(TurnRequest::production(
            "p-1111111111111111",
            "chat-crash",
            "run-1",
            user_messages("think"),
        ))
        .await
        .unwrap();
    let pid1 = first.worker_pid();

    // Kill the worker while Turn 1 is admitted and in flight.
    assert!(Command::new("kill")
        .args(["-9", &pid1.to_string()])
        .status()
        .unwrap()
        .success());

    let first_err = timeout(TEST_TIMEOUT, collect_events(&mut first))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(first_err, ExecutionError::WorkerCrashed));

    // Restart #1 (within max_restarts = 1) succeeds with a new PID.
    let mut second = supervisor
        .start_turn(TurnRequest::production(
            "p-1111111111111111",
            "chat-crash",
            "run-2",
            user_messages("think"),
        ))
        .await
        .unwrap();
    let pid2 = second.worker_pid();
    assert_ne!(pid1, pid2);
    assert_eq!(supervisor.snapshot().crash_restarts, 1);

    // Kill again; Turn 2 must fail without replay, and Turn 3 must hit RestartLimitExceeded.
    assert!(Command::new("kill")
        .args(["-9", &pid2.to_string()])
        .status()
        .unwrap()
        .success());

    let second_err = timeout(TEST_TIMEOUT, collect_events(&mut second))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(second_err, ExecutionError::WorkerCrashed));

    let third_err = supervisor
        .start_turn(TurnRequest::prompt("plain"))
        .await
        .unwrap_err();
    assert!(matches!(third_err, ExecutionError::RestartLimitExceeded));

    supervisor.shutdown().await.unwrap();
}

#[tokio::test]
async fn idle_reclamation_exits_node_and_restarts_cleanly_on_next_turn() {
    let home = tempfile::tempdir().unwrap();
    let config = demo_config(home.path(), Duration::from_millis(200), 0);
    let supervisor = ExecutionSupervisor::new(config);

    let mut first = supervisor
        .start_turn(TurnRequest::prompt("plain"))
        .await
        .unwrap();
    let pid1 = first.worker_pid();

    let events = timeout(TEST_TIMEOUT, collect_events(&mut first))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        events.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));

    // Wait for idle timeout reclamation to drain and exit PID1.
    timeout(Duration::from_secs(5), async {
        while supervisor.snapshot().reclaimed_count == 0 {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();

    let snap = supervisor.snapshot();
    assert_eq!(snap.worker_pid, None);
    assert_eq!(snap.active_turns, 0);
    assert_eq!(snap.reclaimed_count, 1);
    assert_eq!(snap.crash_restarts, 0);
    assert!(!process_exists(pid1));

    // Next turn after idle reclamation transparently starts a fresh worker even with max_restarts = 0!
    let mut second = supervisor
        .start_turn(TurnRequest::prompt("plain"))
        .await
        .unwrap();
    let pid2 = second.worker_pid();
    assert_ne!(pid1, pid2);

    let events = timeout(TEST_TIMEOUT, collect_events(&mut second))
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        events.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));

    supervisor.shutdown().await.unwrap();
}

#[tokio::test]
async fn turn_arriving_during_idle_shutdown_waits_and_runs_on_fresh_worker_without_dropping() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("slow_drain.sh");
    let drain_marker = home.path().join("draining");
    let secret_dump = home.path().join("secret_seen");

    fs::write(
        &script,
        r#"#!/bin/sh
if [ -n "$CODEBERG_TEST_STALE_SECRET" ]; then
  echo "$CODEBERG_TEST_STALE_SECRET" > secret_seen
fi
echo '{"version":1,"type":"ready"}'
while IFS= read -r line; do
  case "$line" in
    *'"op":"shutdown"'*)
      echo "$$" > draining
      /bin/sleep 0.25
      echo '{"version":1,"type":"shutdown"}'
      exit 0
      ;;
    *'"op":"start"'*)
      rest=${line#*\"id\":}
      id=${rest%%[!0-9]*}
      printf '{"version":1,"type":"event","id":%s,"data":{"type":"text-delta","delta":"ok-%s"}}\n' "$id" "$$"
      printf '{"version":1,"type":"end","id":%s,"status":"completed"}\n' "$id"
      ;;
  esac
done
"#,
    )
    .unwrap();

    // Set a secret in parent env to verify child env isolation excludes it.
    std::env::set_var("CODEBERG_TEST_STALE_SECRET", "must-not-leak");

    let mut config =
        ExecutionConfig::new(PathBuf::from("/bin/sh"), script, home.path().to_path_buf());
    config.idle_timeout = Duration::from_millis(80);
    config.startup_timeout = Duration::from_secs(5);
    config.shutdown_timeout = Duration::from_secs(5);

    let supervisor = Arc::new(ExecutionSupervisor::new(config));

    let mut first = supervisor
        .start_turn(TurnRequest::prompt("turn-1"))
        .await
        .unwrap();
    let pid1 = first.worker_pid();
    let _ = collect_events(&mut first).await.unwrap();

    // Wait until the worker has ACTUALLY entered slow shutdown (Draining state!).
    timeout(Duration::from_secs(5), async {
        while !drain_marker.exists() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    // Fire two concurrent turns right in the middle of idle draining!
    let s1 = Arc::clone(&supervisor);
    let s2 = Arc::clone(&supervisor);

    let (r1, r2) = timeout(TEST_TIMEOUT, async move {
        tokio::join!(
            s1.start_turn(TurnRequest::prompt("turn-2")),
            s2.start_turn(TurnRequest::prompt("turn-3")),
        )
    })
    .await
    .unwrap();

    let mut h2 = r1.unwrap();
    let mut h3 = r2.unwrap();

    assert_ne!(h2.worker_pid(), pid1);
    assert_eq!(h2.worker_pid(), h3.worker_pid());

    let e2 = collect_events(&mut h2).await.unwrap();
    let e3 = collect_events(&mut h3).await.unwrap();

    assert!(matches!(
        e2.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));
    assert!(matches!(
        e3.last(),
        Some(TurnEvent::End {
            status: TurnStatus::Completed,
            ..
        })
    ));

    assert!(
        !secret_dump.exists(),
        "stale parent secret must not leak to worker"
    );

    supervisor.shutdown().await.unwrap();
    std::env::remove_var("CODEBERG_TEST_STALE_SECRET");
}
