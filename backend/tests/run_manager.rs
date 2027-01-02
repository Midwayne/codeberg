#![cfg(unix)]

use codeberg_d::run_manager::{
    request_fingerprint, run_id, AbortReason, BoxFuture, ExecutionEvent, ExecutionRequest,
    ExecutionStream, JournalEntry, MessageRefs, ProjectRuns, RunError, RunExecutor, RunInput,
    RunJournalWriter, RunRecord, RunSessionHook, RunStatus, SettledRunSnapshot, MAX_JOURNAL_BYTES,
};
use codeberg_d::run_replay::{compare_retry, settled_chunks, RetryIdentity};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::sync::{mpsc, Notify};

fn user_message(id: &str, text: &str) -> Value {
    json!({
        "id": id,
        "role": "user",
        "parts": [{ "type": "text", "text": text }],
    })
}

fn base_input(chat_id: &str, request_id: &str, text: &str) -> RunInput {
    RunInput {
        chat_id: chat_id.to_owned(),
        request_id: request_id.to_owned(),
        messages: vec![user_message("u1", text)],
        history: None,
        selection: None,
        trigger: None,
    }
}

struct MockCall {
    tx: mpsc::Sender<ExecutionEvent>,
    request: ExecutionRequest,
}

struct ScriptedExecutor {
    calls: AtomicUsize,
    started_tx: Mutex<Option<mpsc::UnboundedSender<MockCall>>>,
    auto_finish: bool,
}

impl ScriptedExecutor {
    fn channel_driven() -> (Arc<Self>, mpsc::UnboundedReceiver<MockCall>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let exec = Arc::new(Self {
            calls: AtomicUsize::new(0),
            started_tx: Mutex::new(Some(tx)),
            auto_finish: false,
        });

        (exec, rx)
    }

    fn auto_finishing() -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            started_tx: Mutex::new(None),
            auto_finish: true,
        })
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl RunExecutor for ScriptedExecutor {
    fn start(&self, request: ExecutionRequest) -> BoxFuture<'_, Result<ExecutionStream, RunError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel(64);

        if self.auto_finish {
            tokio::spawn(async move {
                let _ = tx
                    .send(ExecutionEvent::Chunk(json!({ "type": "finish" })))
                    .await;
            });
        } else if let Some(sender) = self.started_tx.lock().unwrap().as_ref() {
            let _ = sender.send(MockCall { tx, request });
        }

        Box::pin(async move { Ok(ExecutionStream::new(rx)) })
    }
}

struct GatedSessionHook {
    validate_entered: Notify,
    validate_release: Notify,
    gate_validate: AtomicUsize,
    publish_entered: Notify,
    publish_release: Notify,
    gate_publish: AtomicUsize,
    publish_error: Mutex<Option<String>>,
    settled: Mutex<Vec<SettledRunSnapshot>>,
}

impl GatedSessionHook {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            validate_entered: Notify::new(),
            validate_release: Notify::new(),
            gate_validate: AtomicUsize::new(0),
            publish_entered: Notify::new(),
            publish_release: Notify::new(),
            gate_publish: AtomicUsize::new(0),
            publish_error: Mutex::new(None),
            settled: Mutex::new(Vec::new()),
        })
    }

    fn arm_publish_gate(&self, error: Option<&str>) {
        self.gate_publish.store(1, Ordering::SeqCst);
        *self.publish_error.lock().unwrap() = error.map(ToOwned::to_owned);
    }

    fn arm_validate_gate(&self) {
        self.gate_validate.store(1, Ordering::SeqCst);
    }

    fn settled_snapshots(&self) -> Vec<SettledRunSnapshot> {
        self.settled.lock().unwrap().clone()
    }
}

impl RunSessionHook for GatedSessionHook {
    fn validate_and_restore<'a>(
        &'a self,
        _input: &'a mut RunInput,
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async move {
            if self.gate_validate.swap(0, Ordering::SeqCst) == 1 {
                self.validate_entered.notify_waiters();
                self.validate_release.notified().await;
            }

            Ok(())
        })
    }

    fn on_admission_publish<'a>(
        &'a self,
        _record: &'a RunRecord,
        _messages: &'a [Value],
    ) -> BoxFuture<'a, Result<(), RunError>> {
        Box::pin(async move {
            if self.gate_publish.swap(0, Ordering::SeqCst) == 1 {
                self.publish_entered.notify_waiters();
                self.publish_release.notified().await;

                if let Some(error) = self.publish_error.lock().unwrap().take() {
                    return Err(RunError::internal("disk_unavailable", error));
                }
            }

            Ok(())
        })
    }

    fn on_run_settled<'a>(
        &'a self,
        snapshot: &'a SettledRunSnapshot,
    ) -> BoxFuture<'a, Result<(), RunError>> {
        self.settled.lock().unwrap().push(snapshot.clone());

        Box::pin(async { Ok(()) })
    }
}

async fn emit_standard_text_run(tx: mpsc::Sender<ExecutionEvent>) {
    let chunks = [
        json!({ "type": "start", "messageId": "a1" }),
        json!({ "type": "text-start", "id": "t1" }),
        json!({ "type": "text-delta", "id": "t1", "delta": "Found src/auth.ts" }),
        json!({ "type": "text-end", "id": "t1" }),
        json!({ "type": "finish", "finishReason": "stop" }),
    ];

    for chunk in chunks {
        tx.send(ExecutionEvent::Chunk(chunk)).await.unwrap();
    }
}

#[tokio::test]
async fn concurrent_duplicate_admission_deduplicates_and_rejects_conflicts() {
    let dir = TempDir::new().unwrap();
    let (executor, mut calls) = ScriptedExecutor::channel_driven();
    let runs = Arc::new(ProjectRuns::new(dir.path().to_path_buf(), executor.clone()));

    let input = base_input("chat", "req-1", "Find auth");
    let expected_id = format!("{:x}", Sha256::digest(b"chat:req-1"))[..32].to_owned();
    assert_eq!(run_id("chat", "req-1"), expected_id);

    let (first, duplicate) = tokio::join!(runs.admit(input.clone()), runs.admit(input.clone()));
    let first = first.unwrap();
    let duplicate = duplicate.unwrap();
    assert_eq!(first.id(), expected_id);
    assert_eq!(duplicate.id(), first.id());

    let call = calls.recv().await.unwrap();
    assert_eq!(executor.call_count(), 1);

    let other_req = runs
        .admit(base_input("chat", "req-other", "Find auth"))
        .await
        .err()
        .unwrap();
    assert_eq!(other_req.status, 409);

    let mut changed = input.clone();
    changed.messages = vec![user_message("u1", "Different prompt")];
    let conflict = runs.admit(changed.clone()).await.err().unwrap();
    assert_eq!(conflict.status, 409);

    emit_standard_text_run(call.tx).await;
    first.wait_done().await;

    let retry = runs.admit(input.clone()).await.unwrap();
    assert_eq!(retry.id(), first.id());
    assert_eq!(executor.call_count(), 1);

    let retry_conflict = runs.admit(changed).await.err().unwrap();
    assert_eq!(retry_conflict.status, 409);

    let wire = serde_json::to_string(&json!([&input.messages, &input.trigger])).unwrap();
    assert_eq!(
        compare_retry(dir.path(), "chat", "req-1", &wire).unwrap(),
        RetryIdentity::Same
    );
    assert_eq!(
        compare_retry(dir.path(), "chat", "req-1", "[[],null]").unwrap(),
        RetryIdentity::Conflict
    );

    runs.close().await;
}

#[tokio::test]
async fn stop_before_admission_and_during_validation_rejects_later_admit() {
    let dir = TempDir::new().unwrap();
    let executor = ScriptedExecutor::auto_finishing();
    let hook = GatedSessionHook::new();
    let runs = Arc::new(ProjectRuns::with_session_hook(
        dir.path().to_path_buf(),
        executor.clone(),
        hook.clone(),
    ));

    runs.stop("chat", "req-pre", true).await.unwrap();

    let rejected = runs
        .admit(base_input("chat", "req-pre", "Find auth"))
        .await
        .err()
        .unwrap();
    assert_eq!(rejected.status, 409);
    assert_eq!(executor.call_count(), 0);
    assert!(!runs.busy());

    hook.arm_validate_gate();
    let runs_admit = Arc::clone(&runs);
    let admit_task = tokio::spawn(async move {
        runs_admit
            .admit(base_input("chat", "req-val", "Find auth"))
            .await
    });

    hook.validate_entered.notified().await;
    let runs_stop = Arc::clone(&runs);
    let stop_task = tokio::spawn(async move { runs_stop.stop("chat", "req-val", true).await });
    tokio::task::yield_now().await;
    hook.validate_release.notify_waiters();

    stop_task.await.unwrap().unwrap();
    let err = admit_task.await.unwrap().err().unwrap();
    assert_eq!(err.status, 409);
    assert_eq!(executor.call_count(), 0);
    assert!(!runs.busy());

    let next = runs
        .admit(base_input("chat", "req-ok", "Try another route"))
        .await
        .unwrap();
    next.wait_done().await;
    assert_eq!(executor.call_count(), 1);

    runs.close().await;
}

#[tokio::test]
async fn stop_during_initial_publication_honors_stop_with_zero_executor_calls() {
    for by_request in [true, false] {
        let dir = TempDir::new().unwrap();
        let executor = ScriptedExecutor::auto_finishing();
        let hook = GatedSessionHook::new();
        let runs = Arc::new(ProjectRuns::with_session_hook(
            dir.path().to_path_buf(),
            executor.clone(),
            hook.clone(),
        ));
        let input = base_input("chat", "request", "Find auth");

        hook.arm_publish_gate(None);
        let runs_admit = Arc::clone(&runs);
        let admit_input = input.clone();
        let admit_task = tokio::spawn(async move { runs_admit.admit(admit_input).await });

        hook.publish_entered.notified().await;

        let target = if by_request {
            input.request_id.clone()
        } else {
            run_id(&input.chat_id, &input.request_id)
        };
        let runs_stop = Arc::clone(&runs);
        let stop_task =
            tokio::spawn(async move { runs_stop.stop("chat", &target, by_request).await });

        let runs_find = Arc::clone(&runs);
        let reconnect_task =
            tokio::spawn(async move { runs_find.find_request("chat", "request").await });

        tokio::task::yield_now().await;
        hook.publish_release.notify_waiters();

        let run = admit_task.await.unwrap().unwrap();
        stop_task.await.unwrap().unwrap();
        let reconnected = reconnect_task.await.unwrap().unwrap().unwrap();

        assert_eq!(executor.call_count(), 0);
        assert_eq!(run.status(), RunStatus::Stopped);
        assert_eq!(reconnected.id(), run.id());
        assert!(!runs.busy());

        let events = runs.stream(&run, 0).unwrap().collect_all().await;
        assert_eq!(
            events,
            vec![json!({ "type": "abort", "reason": "Stopped by user" })]
        );

        let retry = runs.admit(input.clone()).await.unwrap();
        assert_eq!(retry.id(), run.id());
        assert_eq!(executor.call_count(), 0);

        let restarted = ProjectRuns::new(dir.path().to_path_buf(), executor.clone());
        let loaded = restarted
            .find_request("chat", "request")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.status(), RunStatus::Stopped);
        assert_eq!(
            restarted.stream(&loaded, 0).unwrap().collect_all().await,
            vec![json!({ "type": "abort", "reason": "Stopped by user" })]
        );

        let follow_up = restarted
            .admit(base_input("chat", "follow-up", "Try again"))
            .await
            .unwrap();
        follow_up.wait_done().await;
        assert_eq!(executor.call_count(), 1);

        runs.close().await;
        restarted.close().await;
    }
}

#[tokio::test]
async fn stop_by_request_id_remembered_when_initial_publication_fails() {
    let dir = TempDir::new().unwrap();
    let executor = ScriptedExecutor::auto_finishing();
    let hook = GatedSessionHook::new();
    let runs = Arc::new(ProjectRuns::with_session_hook(
        dir.path().to_path_buf(),
        executor.clone(),
        hook.clone(),
    ));
    let input = base_input("chat", "request", "Find auth");

    hook.arm_publish_gate(Some("disk unavailable"));
    let runs_admit = Arc::clone(&runs);
    let admit_input = input.clone();
    let admit_task = tokio::spawn(async move { runs_admit.admit(admit_input).await });

    hook.publish_entered.notified().await;
    let runs_stop = Arc::clone(&runs);
    let stop_task = tokio::spawn(async move { runs_stop.stop("chat", "request", true).await });

    tokio::task::yield_now().await;
    hook.publish_release.notify_waiters();

    stop_task.await.unwrap().unwrap();
    let err = admit_task.await.unwrap().err().unwrap();
    assert_eq!(err.message, "disk unavailable");
    assert!(runs
        .find_request("chat", "request")
        .await
        .unwrap()
        .is_none());
    assert_eq!(executor.call_count(), 0);
    assert!(!runs.busy());

    let retry = runs.admit(input).await.err().unwrap();
    assert_eq!(retry.status, 409);
    assert_eq!(executor.call_count(), 0);

    runs.close().await;
}

#[tokio::test]
async fn stop_during_live_stream_aborts_executor_and_settles_open_exchanges() {
    let dir = TempDir::new().unwrap();
    let (executor, mut calls) = ScriptedExecutor::channel_driven();
    let runs = Arc::new(ProjectRuns::new(dir.path().to_path_buf(), executor.clone()));

    let missing = runs.stop("chat", "unknown-run", false).await.err().unwrap();
    assert_eq!(missing.status, 404);

    let run = runs
        .admit(base_input("chat", "req-live", "Inspect repo"))
        .await
        .unwrap();
    let call = calls.recv().await.unwrap();
    let signal = call.request.signal.clone();

    call.tx
        .send(ExecutionEvent::Chunk(json!({ "type": "start" })))
        .await
        .unwrap();
    call.tx
        .send(ExecutionEvent::Chunk(json!({
            "type": "tool-input-available",
            "toolCallId": "sub1",
            "toolName": "run_subagents",
            "input": {},
        })))
        .await
        .unwrap();
    call.tx
        .send(ExecutionEvent::Chunk(json!({
            "type": "tool-output-available",
            "toolCallId": "sub1",
            "preliminary": true,
            "output": {
                "results": [
                    { "agent_id": "a1", "status": "completed", "report": "done report" },
                    { "agent_id": "a2", "status": "running", "activity": "grep" }
                ]
            }
        })))
        .await
        .unwrap();
    call.tx
        .send(ExecutionEvent::Chunk(
            json!({ "type": "text-start", "id": "t1" }),
        ))
        .await
        .unwrap();

    let mut live_stream = runs.stream(&run, 0).unwrap();
    let first = live_stream.next().await.unwrap();
    assert_eq!(first["type"], "start");
    assert_eq!(first["messageId"], run.id());
    for _ in 0..3 {
        let _ = live_stream.next().await.unwrap();
    }

    runs.stop("chat", run.id(), false).await.unwrap();

    assert!(signal.is_aborted());
    assert_eq!(signal.reason(), Some(AbortReason::Stop));
    assert_eq!(run.status(), RunStatus::Stopped);
    assert!(!runs.busy());

    let tail = live_stream.collect_all().await;
    assert_eq!(tail[0]["type"], "tool-output-available");
    assert_eq!(tail[0]["toolCallId"], "sub1");
    assert_eq!(tail[0]["output"]["results"][0]["report"], "done report");
    assert_eq!(tail[0]["output"]["results"][1]["status"], "failed");
    assert_eq!(tail[1], json!({ "type": "text-end", "id": "t1" }));
    assert_eq!(
        tail[2],
        json!({ "type": "abort", "reason": "Stopped by user" })
    );

    runs.close().await;
}

#[tokio::test]
async fn reconnect_during_pending_admission_waits_for_success_and_hides_rollback() {
    let dir = TempDir::new().unwrap();
    let executor = ScriptedExecutor::auto_finishing();
    let hook = GatedSessionHook::new();
    let runs = Arc::new(ProjectRuns::with_session_hook(
        dir.path().to_path_buf(),
        executor.clone(),
        hook.clone(),
    ));

    // Rollback case (R2-5j)
    hook.arm_publish_gate(Some("disk unavailable"));
    let runs_admit = Arc::clone(&runs);
    let admit_task = tokio::spawn(async move {
        runs_admit
            .admit(base_input("chat", "req-fail", "Find auth"))
            .await
    });

    hook.publish_entered.notified().await;
    assert!(runs.active_request("chat", "req-fail").is_none());
    assert!(runs
        .find_request("other", "req-fail")
        .await
        .unwrap()
        .is_none());

    let runs_find = Arc::clone(&runs);
    let reconnect = tokio::spawn(async move { runs_find.find_request("chat", "req-fail").await });
    tokio::task::yield_now().await;
    hook.publish_release.notify_waiters();

    assert_eq!(
        admit_task.await.unwrap().err().unwrap().message,
        "disk unavailable"
    );
    assert!(reconnect.await.unwrap().unwrap().is_none());
    assert_eq!(executor.call_count(), 0);
    assert!(!dir.path().join(".runs/chat/.messages").exists());

    // Success case (R2-5j)
    hook.arm_publish_gate(None);
    let runs_admit = Arc::clone(&runs);
    let admit_task = tokio::spawn(async move {
        runs_admit
            .admit(base_input("chat", "req-ok", "Find auth"))
            .await
    });

    hook.publish_entered.notified().await;
    assert!(runs.active_request("chat", "req-ok").is_none());

    let runs_find = Arc::clone(&runs);
    let reconnect = tokio::spawn(async move { runs_find.find_request("chat", "req-ok").await });
    tokio::task::yield_now().await;
    hook.publish_release.notify_waiters();

    let admitted = admit_task.await.unwrap().unwrap();
    let reconnected = reconnect.await.unwrap().unwrap().unwrap();
    assert_eq!(reconnected.id(), admitted.id());

    admitted.wait_done().await;
    runs.close().await;
}

#[tokio::test]
async fn live_cursor_streaming_multi_subscriber_disconnect_and_bounds() {
    let dir = TempDir::new().unwrap();
    let (executor, mut calls) = ScriptedExecutor::channel_driven();
    let runs = Arc::new(ProjectRuns::new(dir.path().to_path_buf(), executor.clone()));

    let run = runs
        .admit(base_input("chat", "req-stream", "Find auth"))
        .await
        .unwrap();
    let call = calls.recv().await.unwrap();
    let signal = call.request.signal.clone();

    let mut sub_a = runs.stream(&run, 0).unwrap();
    let sub_c = runs.stream(&run, 0).unwrap();

    emit_standard_text_run(call.tx).await;

    let first = sub_a.next().await.unwrap();
    assert_eq!(first["type"], "start");
    drop(sub_a);

    run.wait_done().await;
    assert!(!signal.is_aborted());
    assert_eq!(run.status(), RunStatus::Completed);

    let all_c = sub_c.collect_all().await;
    assert_eq!(all_c.len(), 5);

    let suffix = runs.stream(&run, 1).unwrap().collect_all().await;
    let types: Vec<&str> = suffix
        .iter()
        .map(|chunk| chunk["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        vec!["text-start", "text-delta", "text-end", "finish"]
    );

    let at_end = runs.stream(&run, 5).unwrap().collect_all().await;
    assert!(at_end.is_empty());

    let out_of_bounds = runs.stream(&run, 6).err().unwrap();
    assert_eq!(out_of_bounds.status, 400);

    let disk_chunks = settled_chunks(dir.path(), "chat", run.id(), 1).unwrap();
    assert_eq!(disk_chunks.len(), 4);

    runs.close().await;
}

#[tokio::test]
async fn journal_group_commit_32mib_limit_and_handle_release() {
    let dir = TempDir::new().unwrap();
    let run_dir = dir.path().join(".runs/chat/run1");
    let journal = RunJournalWriter::new(run_dir.clone());

    let mut record = RunRecord {
        id: "run1".into(),
        chat_id: "chat".into(),
        request_id: "r1".into(),
        fingerprint: request_fingerprint(&base_input("chat", "r1", "hi")).unwrap(),
        status: RunStatus::Running,
        created_at: 1,
        finished_at: None,
        error: None,
        selection: None,
        trigger: None,
        messages: Some(vec![user_message("u1", "hi")]),
        message_refs: MessageRefs::Absent,
        extra: Map::new(),
    };
    journal.create(&mut record).await.unwrap();

    // Concurrent appends share group-commit batching.
    let e1 = JournalEntry::Chunk(json!({ "type": "text-delta", "id": "t", "delta": "1" }));
    let e2 = JournalEntry::Chunk(json!({ "type": "text-delta", "id": "t", "delta": "2" }));
    let e3 = JournalEntry::Chunk(json!({ "type": "text-delta", "id": "t", "delta": "3" }));
    let (a, b, c) = tokio::join!(
        journal.append(&e1),
        journal.append(&e2),
        journal.append(&e3)
    );
    a.unwrap();
    b.unwrap();
    c.unwrap();

    journal.close().await.unwrap();
    assert!(!journal.has_open_handle());

    // Post-close append still writes and releases its file handle immediately (R2-5i).
    journal
        .append(&JournalEntry::Chunk(
            json!({ "type": "text-delta", "id": "t", "delta": "late" }),
        ))
        .await
        .unwrap();
    assert!(!journal.has_open_handle());

    // Real 32 MiB size bound enforcement.
    let cap_dir = dir.path().join(".runs/chat/cap");
    let cap_journal = RunJournalWriter::new(cap_dir);
    let mut cap_record = record.clone();
    cap_record.id = "cap".into();
    cap_journal.create(&mut cap_record).await.unwrap();

    let one_mib_chunk = JournalEntry::Chunk(json!({
        "type": "text-delta",
        "id": "t",
        "delta": "x".repeat(1024 * 1024),
    }));
    assert_eq!(MAX_JOURNAL_BYTES, 32 * 1024 * 1024);

    for _ in 0..31 {
        cap_journal.append(&one_mib_chunk).await.unwrap();
    }

    let overflow = cap_journal.append(&one_mib_chunk).await.unwrap_err();
    assert!(overflow.to_string().contains("32 MiB"));
    cap_journal.close().await.unwrap();
    assert!(!cap_journal.has_open_handle());

    // Checkpoint replacement failure leaves no open handle (R2-5i).
    let fail_dir = dir.path().join(".runs/chat/fail_ckpt");
    fs::create_dir_all(fail_dir.join("run.json")).unwrap();
    let fail_journal = RunJournalWriter::new(fail_dir);
    fail_journal
        .append(&JournalEntry::Chunk(
            json!({ "type": "error", "errorText": "x" }),
        ))
        .await
        .unwrap();
    assert!(fail_journal.save(&mut cap_record).await.is_err());
    fail_journal.close().await.unwrap();
    assert!(!fail_journal.has_open_handle());
}

#[tokio::test]
async fn external_payload_offloading_and_shared_history_integrity() {
    let dir = TempDir::new().unwrap();
    let chat_runs = dir.path().join(".runs/chat");
    let history = vec![user_message("u1", "first"), user_message("u2", "second")];

    let mut rec1 = RunRecord {
        id: "run1".into(),
        chat_id: "chat".into(),
        request_id: "r1".into(),
        fingerprint: "a".repeat(64),
        status: RunStatus::Completed,
        created_at: 1,
        finished_at: Some(2),
        error: None,
        selection: None,
        trigger: None,
        messages: Some(history[..1].to_vec()),
        message_refs: MessageRefs::Absent,
        extra: Map::new(),
    };
    let mut rec2 = rec1.clone();
    rec2.id = "run2".into();
    rec2.messages = Some(history.clone());

    let j1 = RunJournalWriter::new(chat_runs.join("run1"));
    let j2 = RunJournalWriter::new(chat_runs.join("run2"));
    j1.create(&mut rec1).await.unwrap();
    j2.create(&mut rec2).await.unwrap();

    let message_files: Vec<_> = fs::read_dir(chat_runs.join(".messages")).unwrap().collect();
    assert_eq!(message_files.len(), 2);

    let saved_json: Value =
        serde_json::from_slice(&fs::read(chat_runs.join("run2/run.json")).unwrap()).unwrap();
    assert!(saved_json.get("messages").is_none());
    assert_eq!(saved_json["messageRefs"].as_array().unwrap().len(), 2);

    let loaded = j2.read().await.unwrap().unwrap();
    assert_eq!(j2.history(&loaded.record).await.unwrap(), history);

    // Offload identical 120 KiB tool outputs into one .outputs/<sha256> file.
    let big_output = json!({ "body": "x".repeat(120_000) });
    for tool_id in ["first", "second"] {
        let mut tool = Map::new();
        tool.insert("id".into(), json!(tool_id));
        tool.insert("name".into(), json!("read_file"));
        tool.insert("state".into(), json!("completed"));
        tool.insert("output".into(), big_output.clone());
        j2.append(&JournalEntry::Tool(tool)).await.unwrap();
    }
    j2.close().await.unwrap();

    let output_files: Vec<_> = fs::read_dir(chat_runs.join("run2/.outputs"))
        .unwrap()
        .collect();
    assert_eq!(output_files.len(), 1);
    assert!(fs::read(chat_runs.join("run2/events.jsonl")).unwrap().len() < 1024);

    let restored = RunJournalWriter::new(chat_runs.join("run2"))
        .read()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(restored.entries.len(), 2);
    for entry in restored.entries {
        match entry {
            JournalEntry::Tool(fields) => assert_eq!(fields["output"], big_output),
            JournalEntry::Chunk(_) => panic!("expected tool entry"),
        }
    }

    // Corrupting a shared history file is rejected.
    let MessageRefs::Valid(refs) = &loaded.record.message_refs else {
        panic!("expected valid messageRefs");
    };
    fs::write(
        chat_runs
            .join(".messages")
            .join(format!("{}.json", refs[0])),
        serde_json::to_vec(&user_message("u1", "tampered")).unwrap(),
    )
    .unwrap();
    assert!(j2.history(&loaded.record).await.is_err());

    // Explicit null messageRefs is rejected.
    let null_dir = chat_runs.join("null_refs");
    fs::create_dir_all(&null_dir).unwrap();
    fs::write(
        null_dir.join("run.json"),
        serde_json::to_vec(&json!({
            "id": "null_refs",
            "chatId": "chat",
            "status": "completed",
            "messageRefs": null,
        }))
        .unwrap(),
    )
    .unwrap();
    let j_null = RunJournalWriter::new(null_dir);
    let loaded_null = j_null.read().await.unwrap().unwrap();
    assert!(j_null.history(&loaded_null.record).await.is_err());
}

#[tokio::test]
async fn startup_recovery_settles_interrupted_journals_via_run_replay() {
    let dir = TempDir::new().unwrap();
    let run_dir = dir.path().join(".runs/chat/run_orphan");
    fs::create_dir_all(run_dir.join(".outputs")).unwrap();

    let payload = br#"{"body":"saved"}"#;
    let digest = format!("{:x}", Sha256::digest(payload));
    fs::write(run_dir.join(".outputs").join(&digest), payload).unwrap();

    fs::write(
        run_dir.join("run.json"),
        serde_json::to_vec(&json!({
            "id": "run_orphan",
            "chatId": "chat",
            "requestId": "req-orphan",
            "fingerprint": "a".repeat(64),
            "status": "running",
            "createdAt": 100,
        }))
        .unwrap(),
    )
    .unwrap();

    let mut events = format!(
        "{{\"kind\":\"tool\",\"id\":\"t1\",\"name\":\"grep\",\"state\":\"completed\",\"outputRef\":\"{digest}\"}}\n\
         {{\"kind\":\"chunk\",\"chunk\":{{\"type\":\"text-start\",\"id\":\"txt\"}}}}\n"
    )
    .into_bytes();
    events.extend_from_slice(b"{\"kind\":\"chunk\",\"chunk\":{\"type\":\"text-delta\"");
    fs::write(run_dir.join("events.jsonl"), &events).unwrap();

    let executor = ScriptedExecutor::auto_finishing();
    let hook = GatedSessionHook::new();
    let runs =
        ProjectRuns::with_session_hook(dir.path().to_path_buf(), executor.clone(), hook.clone());

    runs.initialize().await.unwrap();
    assert_eq!(executor.call_count(), 0);
    assert_eq!(hook.settled_snapshots().len(), 1);

    let recovered = runs
        .find("chat", Some("run_orphan"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(recovered.status(), RunStatus::Interrupted);
    assert_eq!(recovered.tools().len(), 1);
    assert_eq!(recovered.tools()[0]["output"], json!({ "body": "saved" }));

    let replayed = runs.stream(&recovered, 0).unwrap().collect_all().await;
    assert_eq!(replayed.len(), 3);
    assert_eq!(replayed[0]["type"], "text-start");
    assert_eq!(replayed[1], json!({ "type": "text-end", "id": "txt" }));
    assert_eq!(replayed[2]["type"], "error");
    assert!(replayed[2]["errorText"]
        .as_str()
        .unwrap()
        .contains("Server restarted"));

    assert_eq!(
        settled_chunks(dir.path(), "chat", "run_orphan", 0)
            .unwrap()
            .len(),
        3
    );

    runs.close().await;
}

#[tokio::test]
async fn graceful_shutdown_aborts_active_runs_and_rejects_new_admissions() {
    let dir = TempDir::new().unwrap();
    let (executor, mut calls) = ScriptedExecutor::channel_driven();
    let runs = Arc::new(ProjectRuns::new(dir.path().to_path_buf(), executor.clone()));

    let run = runs
        .admit(base_input("chat", "req-shutdown", "Long search"))
        .await
        .unwrap();
    let call = calls.recv().await.unwrap();
    let signal = call.request.signal.clone();

    call.tx
        .send(ExecutionEvent::Chunk(json!({
            "type": "tool-input-start",
            "toolCallId": "c1",
            "toolName": "grep",
        })))
        .await
        .unwrap();

    let mut stream = runs.stream(&run, 0).unwrap();
    let _ = stream.next().await.unwrap();

    runs.close().await;

    assert!(signal.is_aborted());
    assert_eq!(signal.reason(), Some(AbortReason::Shutdown));
    assert_eq!(run.status(), RunStatus::Interrupted);
    assert!(!run.journal().has_open_handle());
    assert!(!runs.busy());

    let tail = stream.collect_all().await;
    assert_eq!(tail[0]["type"], "tool-input-error");
    assert_eq!(tail[0]["toolCallId"], "c1");
    assert_eq!(
        tail[1],
        json!({ "type": "error", "errorText": "Search interrupted: shutdown" })
    );

    let after_close = runs
        .admit(base_input("chat", "req-after", "Too late"))
        .await
        .err()
        .unwrap();
    assert_eq!(after_close.status, 503);
}

#[tokio::test]
async fn failed_or_aborted_run_with_existing_terminal_chunk_does_not_emit_duplicate() {
    let dir = TempDir::new().unwrap();
    let (executor, mut calls) = ScriptedExecutor::channel_driven();
    let runs = Arc::new(ProjectRuns::new(dir.path().to_path_buf(), executor.clone()));

    let error_run = runs
        .admit(base_input("chat-err", "req-err", "Trigger error chunk"))
        .await
        .unwrap();
    let err_call = calls.recv().await.unwrap();

    err_call
        .tx
        .send(ExecutionEvent::Chunk(json!({
            "type": "text-start",
            "id": "t1",
        })))
        .await
        .unwrap();
    err_call
        .tx
        .send(ExecutionEvent::Chunk(json!({
            "type": "error",
            "errorText": "upstream provider failed",
        })))
        .await
        .unwrap();
    drop(err_call.tx);

    let err_chunks = runs.stream(&error_run, 0).unwrap().collect_all().await;
    assert_eq!(error_run.status(), RunStatus::Failed);

    let error_count = err_chunks
        .iter()
        .filter(|chunk| chunk["type"] == "error")
        .count();
    assert_eq!(error_count, 1, "chunks: {err_chunks:?}");
    assert!(err_chunks
        .iter()
        .any(|c| c == &json!({ "type": "text-end", "id": "t1" })));

    let abort_run = runs
        .admit(base_input("chat-abort", "req-abort", "Trigger abort chunk"))
        .await
        .unwrap();
    let abort_call = calls.recv().await.unwrap();

    abort_call
        .tx
        .send(ExecutionEvent::Chunk(json!({
            "type": "abort",
            "reason": "client stopped",
        })))
        .await
        .unwrap();
    drop(abort_call.tx);

    let abort_chunks = runs.stream(&abort_run, 0).unwrap().collect_all().await;
    assert_eq!(abort_run.status(), RunStatus::Stopped);

    let abort_count = abort_chunks
        .iter()
        .filter(|chunk| chunk["type"] == "abort")
        .count();
    assert_eq!(abort_count, 1, "chunks: {abort_chunks:?}");
    assert_eq!(
        settled_chunks(dir.path(), "chat-abort", abort_run.id(), 0)
            .unwrap()
            .len(),
        1
    );

    runs.close().await;
}
