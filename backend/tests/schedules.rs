use codeberg_d::schedules::{
    background_job_id, background_public_status, next_due_at, occurrence_request_id, AdmitOutcome,
    BackgroundJob, BackgroundJobStatus, BackgroundStore, BoxFuture, DispatchRequest,
    ProjectScheduler, RunOutcomeStatus, RunSnapshot, ScheduleDispatcher, ScheduleError,
    ScheduleInput, ScheduleOwner, ScheduleStatus, ScheduledRun, ToolOutcome,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[cfg(unix)]
use codeberg_d::schedules::discover_pending_queues;
#[cfg(unix)]
use std::os::unix::fs::symlink;

const BASE_NOW_MS: i64 = 1_767_225_600_000; // 2026-01-01T00:00:00Z

#[derive(Default)]
struct MockState {
    runs_by_request: HashMap<(String, String), RunSnapshot>,
    runs_by_id: HashMap<(String, String), RunSnapshot>,
    active_by_chat: HashMap<String, RunSnapshot>,
    admitted: Vec<DispatchRequest>,
    aborted: Vec<(String, String)>,
    deleted_chats: Vec<String>,
    conflict_once: bool,
    auto_complete_status: Option<RunOutcomeStatus>,
    auto_complete_error: Option<String>,
    next_run_seq: usize,
    admit_entered: Option<Arc<Notify>>,
    admit_release: Option<Arc<Notify>>,
}

#[derive(Clone, Default)]
struct MockDispatcher {
    state: Arc<Mutex<MockState>>,
}

impl MockDispatcher {
    fn new() -> Self {
        Self::default()
    }

    fn set_auto_complete(&self, status: RunOutcomeStatus, error: Option<&str>) {
        let mut guard = self.state.lock().unwrap();
        guard.auto_complete_status = Some(status);
        guard.auto_complete_error = error.map(ToOwned::to_owned);
    }

    fn insert_run(&self, chat_id: &str, request_id: Option<&str>, run: RunSnapshot) {
        let mut guard = self.state.lock().unwrap();

        if !run.is_settled() {
            guard.active_by_chat.insert(chat_id.into(), run.clone());
        } else if guard
            .active_by_chat
            .get(chat_id)
            .is_some_and(|active| active.id == run.id)
        {
            guard.active_by_chat.remove(chat_id);
        }

        if let Some(req_id) = request_id {
            guard
                .runs_by_request
                .insert((chat_id.into(), req_id.into()), run.clone());
        }

        guard
            .runs_by_id
            .insert((chat_id.into(), run.id.clone()), run);
    }

    fn settle_request(
        &self,
        chat_id: &str,
        request_id: &str,
        status: RunOutcomeStatus,
        error: Option<&str>,
    ) {
        let mut guard = self.state.lock().unwrap();

        if let Some(run) = guard
            .runs_by_request
            .get_mut(&(chat_id.into(), request_id.into()))
        {
            run.status = status;
            run.error = error.map(ToOwned::to_owned);
            let updated = run.clone();
            let run_id = updated.id.clone();

            guard
                .runs_by_id
                .insert((chat_id.into(), run_id.clone()), updated);

            if guard
                .active_by_chat
                .get(chat_id)
                .is_some_and(|active| active.id == run_id)
            {
                guard.active_by_chat.remove(chat_id);
            }
        }
    }

    fn mark_chat_deleted(&self, chat_id: &str) {
        self.state
            .lock()
            .unwrap()
            .deleted_chats
            .push(chat_id.into());
    }

    fn set_conflict_once(&self) {
        self.state.lock().unwrap().conflict_once = true;
    }

    fn set_admit_gate(&self, entered: Arc<Notify>, release: Arc<Notify>) {
        let mut guard = self.state.lock().unwrap();
        guard.admit_entered = Some(entered);
        guard.admit_release = Some(release);
    }

    fn admitted_requests(&self) -> Vec<DispatchRequest> {
        self.state.lock().unwrap().admitted.clone()
    }

    fn aborted_requests(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().aborted.clone()
    }
}

impl ScheduleDispatcher for MockDispatcher {
    fn find_request<'a>(
        &'a self,
        chat_id: &'a str,
        request_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RunSnapshot>, ScheduleError>> {
        let found = self
            .state
            .lock()
            .unwrap()
            .runs_by_request
            .get(&(chat_id.into(), request_id.into()))
            .cloned();

        Box::pin(async move { Ok(found) })
    }

    fn find_run<'a>(
        &'a self,
        chat_id: &'a str,
        run_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<RunSnapshot>, ScheduleError>> {
        let guard = self.state.lock().unwrap();
        let found = match run_id {
            Some(id) => guard.runs_by_id.get(&(chat_id.into(), id.into())).cloned(),
            None => guard.active_by_chat.get(chat_id).cloned(),
        };

        Box::pin(async move { Ok(found) })
    }

    fn admit<'a>(
        &'a self,
        request: DispatchRequest,
    ) -> BoxFuture<'a, Result<AdmitOutcome, ScheduleError>> {
        Box::pin(async move {
            let (entered, release) = {
                let guard = self.state.lock().unwrap();
                (guard.admit_entered.clone(), guard.admit_release.clone())
            };

            if let Some(notify) = entered {
                notify.notify_one();
            }

            if let Some(gate) = release {
                gate.notified().await;
            }

            let mut guard = self.state.lock().unwrap();

            if guard.deleted_chats.iter().any(|c| c == &request.chat_id) {
                return Ok(AdmitOutcome::ChatDeleted);
            }

            if guard.conflict_once {
                guard.conflict_once = false;
                return Ok(AdmitOutcome::Conflict);
            }

            guard.next_run_seq += 1;
            let run_id = format!("run-{}", guard.next_run_seq);
            let status = guard
                .auto_complete_status
                .unwrap_or(RunOutcomeStatus::Running);
            let error = guard.auto_complete_error.clone();

            let snapshot = RunSnapshot {
                id: run_id.clone(),
                status,
                error,
                selection: request.selection.clone(),
                tools: Vec::new(),
            };

            if !snapshot.is_settled() {
                guard
                    .active_by_chat
                    .insert(request.chat_id.clone(), snapshot.clone());
            }

            guard.runs_by_request.insert(
                (request.chat_id.clone(), request.request_id.clone()),
                snapshot.clone(),
            );
            guard
                .runs_by_id
                .insert((request.chat_id.clone(), run_id.clone()), snapshot);
            guard.admitted.push(request);

            Ok(AdmitOutcome::Admitted { run_id })
        })
    }

    fn abort_request<'a>(
        &'a self,
        chat_id: &'a str,
        request_id: &'a str,
    ) -> BoxFuture<'a, Result<bool, ScheduleError>> {
        let mut guard = self.state.lock().unwrap();
        let active = guard
            .runs_by_request
            .get(&(chat_id.into(), request_id.into()))
            .is_some_and(|run| !run.is_settled());

        if active {
            guard.aborted.push((chat_id.into(), request_id.into()));
        }

        Box::pin(async move { Ok(active) })
    }
}

fn default_owner() -> ScheduleOwner {
    ScheduleOwner {
        chat_id: "chat".into(),
        source_run_id: "origin".into(),
        selection: None,
    }
}

fn seed_background_job(
    sessions_dir: &Path,
    chat_id: &str,
    call_id: &str,
    status: BackgroundJobStatus,
) -> BackgroundJob {
    let id = background_job_id(chat_id, "origin", call_id);
    let job = BackgroundJob {
        chat_id: chat_id.into(),
        source_run_id: "origin".into(),
        id: id.clone(),
        fingerprint: json!(["grep", {"pattern": call_id}]).to_string(),
        tool: "grep".into(),
        args: json!({"pattern": call_id}),
        status,
        created_at: BASE_NOW_MS,
        finished_at: if status.is_unfinished() {
            None
        } else {
            Some(BASE_NOW_MS + 10)
        },
        output: if status == BackgroundJobStatus::Completed {
            Some(json!({"matched": 42}))
        } else {
            None
        },
        progress: Some(json!({"scanned": 10})),
        error: if status == BackgroundJobStatus::Failed {
            Some("boom".into())
        } else {
            None
        },
    };

    let store = BackgroundStore::new(sessions_dir);
    store.write(&job).unwrap();

    job
}

#[tokio::test]
async fn creates_lists_cancels_and_persists_node_compatible_camel_case_json() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    let scheduler = ProjectScheduler::new(dir.path(), dispatcher.clone());

    let owner = ScheduleOwner {
        chat_id: "chat-a".into(),
        source_run_id: "run-1".into(),
        selection: Some(json!({
            "key": "anthropic:claude",
            "model": "anthropic:claude",
            "effort": "provider-default",
            "contextWindow": 8192,
            "diagrams": true
        })),
    };

    let created = scheduler
        .create(
            owner,
            ScheduleInput {
                prompt: "  Check deployment  ".into(),
                delay_seconds: Some(60.0),
                every_seconds: Some(3600.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();

    assert_eq!(created.prompt, "Check deployment");
    assert_eq!(created.due_at, Some(BASE_NOW_MS + 60_000));
    assert_eq!(created.status, ScheduleStatus::Scheduled);
    assert_eq!(created.occurrence, 0);
    assert!(created
        .selection
        .as_ref()
        .unwrap()
        .get("diagrams")
        .is_none());

    // Verify exact on-disk path and Node camelCase schema.
    let raw = fs::read_to_string(dir.path().join(".schedules/queue.json")).unwrap();
    let parsed: Vec<Value> = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0]["chatId"], "chat-a");
    assert_eq!(parsed[0]["sourceRunId"], "run-1");
    assert_eq!(parsed[0]["dueAt"], BASE_NOW_MS + 60_000);
    assert_eq!(parsed[0]["everySeconds"], 3600.0);
    assert_eq!(parsed[0]["createdAt"], BASE_NOW_MS);
    assert_eq!(parsed[0]["status"], "scheduled");
    assert!(parsed[0].get("error").is_none());

    // Chat-scoped listing and cancellation isolation.
    assert_eq!(scheduler.list("chat-a").await.unwrap().len(), 1);
    assert!(scheduler.list("chat-b").await.unwrap().is_empty());
    assert_eq!(scheduler.list_all().await.unwrap().len(), 1);

    let err = scheduler.cancel("chat-b", &created.id).await.unwrap_err();
    assert_eq!(err.status(), 404);

    let cancelled = scheduler.cancel("chat-a", &created.id).await.unwrap();
    assert_eq!(cancelled.status, ScheduleStatus::Cancelled);

    // Cancelled schedule never dispatches even past due time.
    scheduler.tick(BASE_NOW_MS + 120_000).await.unwrap();
    assert!(dispatcher.admitted_requests().is_empty());
}

#[tokio::test]
async fn validates_inputs_in_node_order_and_enforces_chat_history_cap() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    let scheduler = ProjectScheduler::new(dir.path(), dispatcher);

    let invalid_cases = [
        ScheduleInput {
            prompt: "x".into(),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "   ".into(),
            delay_seconds: Some(1.0),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "x".into(),
            delay_seconds: Some(-1.0),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "x".into(),
            run_at: Some("tomorrow".into()),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "x".into(),
            run_at: Some("2027-01-01T10:00:00".into()),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "x".into(),
            delay_seconds: Some(1.0),
            run_at: Some("2027-01-01T10:00:00Z".into()),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "x".into(),
            delay_seconds: Some(1.0),
            every_seconds: Some(59.0),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "x".into(),
            after_tool_call_id: Some("a".into()),
            every_seconds: Some(60.0),
            ..Default::default()
        },
        ScheduleInput {
            prompt: "x".into(),
            delay_seconds: Some(60.0),
            background_job_ids: Some((0..9).map(|i| format!("{i:032x}")).collect()),
            ..Default::default()
        },
    ];

    for input in invalid_cases {
        assert!(scheduler
            .create(default_owner(), input, BASE_NOW_MS)
            .await
            .is_err());
    }

    // Repeat interval error is reported before blank tool call ID error.
    let err = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "x".into(),
                after_tool_call_id: Some("   ".into()),
                every_seconds: Some(120.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap_err();
    assert!(err.message().contains("Repeat intervals"));

    // Accepts ISO timestamp without seconds when timezone is explicit.
    let absolute = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "At noon".into(),
                run_at: Some("2026-01-01T12:00Z".into()),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    assert_eq!(absolute.due_at, Some(BASE_NOW_MS + 12 * 3_600_000));

    // Evicts oldest terminal schedule at 100 entries, never evicts active schedules.
    let mut seeded: Vec<ScheduledRun> = (0..100)
        .map(|idx| ScheduledRun {
            id: format!("done-{idx}"),
            chat_id: "chat-cap".into(),
            source_run_id: "origin".into(),
            selection: None,
            prompt: "done".into(),
            due_at: Some(BASE_NOW_MS + idx),
            every_seconds: None,
            after_tool_call_id: None,
            background_job_ids: None,
            status: ScheduleStatus::Completed,
            occurrence: 0,
            created_at: BASE_NOW_MS + idx,
            last_run_id: None,
            error: None,
        })
        .collect();
    scheduler.store().write(&seeded).unwrap();

    let added = scheduler
        .create(
            ScheduleOwner {
                chat_id: "chat-cap".into(),
                source_run_id: "origin".into(),
                selection: None,
            },
            ScheduleInput {
                prompt: "fresh".into(),
                delay_seconds: Some(10.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();

    let list = scheduler.list("chat-cap").await.unwrap();
    assert_eq!(list.len(), 100);
    assert!(!list.iter().any(|j| j.id == "done-0"));
    assert!(list.iter().any(|j| j.id == added.id));

    for job in &mut seeded {
        job.status = ScheduleStatus::Scheduled;
    }
    scheduler.store().write(&seeded).unwrap();

    let cap_err = scheduler
        .create(
            ScheduleOwner {
                chat_id: "chat-cap".into(),
                source_run_id: "origin".into(),
                selection: None,
            },
            ScheduleInput {
                prompt: "overflow".into(),
                delay_seconds: Some(10.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap_err();
    assert_eq!(cap_err.status(), 409);
}

#[tokio::test]
async fn one_time_schedule_persists_across_restart_and_dispatches_once() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    dispatcher.set_auto_complete(RunOutcomeStatus::Completed, None);

    let scheduler = ProjectScheduler::new(dir.path(), dispatcher.clone());
    let created = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Check again".into(),
                delay_seconds: Some(60.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    scheduler.close().await;

    let restarted = ProjectScheduler::new(dir.path(), dispatcher.clone());
    let due = created.due_at.unwrap();

    restarted.tick(due - 1).await.unwrap();
    assert!(dispatcher.admitted_requests().is_empty());

    restarted.tick(due).await.unwrap();
    restarted.tick(due + 1).await.unwrap();
    restarted.tick(due + 2).await.unwrap();

    let admitted = dispatcher.admitted_requests();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].request_id, format!("{}-0", created.id));
    assert_eq!(
        admitted[0].follow_up_message["metadata"]["codeberg"],
        json!({ "kind": "scheduled-follow-up", "scheduleId": created.id })
    );

    let stored = restarted.list("chat").await.unwrap();
    assert_eq!(stored[0].status, ScheduleStatus::Completed);
    assert_eq!(stored[0].last_run_id.as_deref(), Some("run-1"));
}

#[tokio::test]
async fn recurring_coalesces_overdue_sleep_survives_backward_clock_jump_and_never_overlaps() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    let scheduler = ProjectScheduler::new(dir.path(), dispatcher.clone());

    // Active run blocks overlapping scheduled dispatch.
    dispatcher.insert_run(
        "chat",
        Some("manual-1"),
        RunSnapshot {
            id: "manual-run".into(),
            status: RunOutcomeStatus::Running,
            error: None,
            selection: None,
            tools: Vec::new(),
        },
    );

    let job = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Hourly check".into(),
                delay_seconds: Some(3600.0),
                every_seconds: Some(3600.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    let first_due = job.due_at.unwrap();
    let jump_now = first_due + 3 * 3_600_000 + 1_800_000; // +3.5 hours

    // Blocked while manual run is active.
    scheduler.tick(jump_now).await.unwrap();
    assert!(dispatcher.admitted_requests().is_empty());

    // Complete manual run, then tick at +3.5h: admits occurrence 0 once.
    dispatcher.settle_request("chat", "manual-1", RunOutcomeStatus::Completed, None);
    scheduler.tick(jump_now).await.unwrap();
    assert_eq!(dispatcher.admitted_requests().len(), 1);
    assert_eq!(
        dispatcher.admitted_requests()[0].request_id,
        format!("{}-0", job.id)
    );

    // Complete occurrence 0 and settle at +3.5h: next due_at coalesces to first_due + 4h.
    dispatcher.settle_request(
        "chat",
        &format!("{}-0", job.id),
        RunOutcomeStatus::Completed,
        None,
    );
    scheduler.tick(jump_now).await.unwrap();

    let settled = scheduler.list("chat").await.unwrap()[0].clone();
    assert_eq!(settled.status, ScheduleStatus::Scheduled);
    assert_eq!(settled.occurrence, 1);
    assert_eq!(settled.due_at, Some(first_due + 4 * 3_600_000));

    // Backward clock jump: two ticks earlier than due_at must not dispatch.
    scheduler.tick(first_due + 2 * 3_600_000).await.unwrap();
    scheduler.tick(first_due + 3 * 3_600_000).await.unwrap();
    assert_eq!(dispatcher.admitted_requests().len(), 1);

    // Advance past second deadline: admits occurrence 1 once.
    let second_due = settled.due_at.unwrap();
    scheduler.tick(second_due).await.unwrap();
    assert_eq!(dispatcher.admitted_requests().len(), 2);
    assert_eq!(
        dispatcher.admitted_requests()[1].request_id,
        format!("{}-1", job.id)
    );

    // Check pure helper for backward clock jump during settlement too.
    assert_eq!(
        next_due_at(second_due, 3600.0, second_due - 5_000).unwrap(),
        second_due + 3_600_000
    );
}

#[tokio::test]
async fn crash_recovery_preserves_occurrence_idempotency_before_and_after_admission() {
    // Case 1: Crash after reservation write BEFORE run admission.
    let dir1 = tempfile::tempdir().unwrap();
    let dispatcher1 = Arc::new(MockDispatcher::new());
    dispatcher1.set_auto_complete(RunOutcomeStatus::Completed, None);

    let s1 = ProjectScheduler::new(dir1.path(), dispatcher1.clone());
    let mut job1 = s1
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Reserved only".into(),
                delay_seconds: Some(10.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    job1.status = ScheduleStatus::Running;
    s1.store().write(&[job1.clone()]).unwrap();
    s1.close().await;

    let restarted1 = ProjectScheduler::new(dir1.path(), dispatcher1.clone());
    restarted1.tick(job1.due_at.unwrap()).await.unwrap();
    restarted1.tick(job1.due_at.unwrap() + 1).await.unwrap();
    assert_eq!(dispatcher1.admitted_requests().len(), 1);
    assert_eq!(
        restarted1.list("chat").await.unwrap()[0].status,
        ScheduleStatus::Completed
    );

    // Case 2: Crash AFTER admission and completion before queue reconciled.
    let dir2 = tempfile::tempdir().unwrap();
    let dispatcher2 = Arc::new(MockDispatcher::new());
    dispatcher2.set_auto_complete(RunOutcomeStatus::Completed, None);

    let s2 = ProjectScheduler::new(dir2.path(), dispatcher2.clone());
    let job2 = s2
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Completed before settle".into(),
                delay_seconds: Some(10.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    s2.tick(job2.due_at.unwrap()).await.unwrap();
    assert_eq!(
        s2.list("chat").await.unwrap()[0].status,
        ScheduleStatus::Running
    );
    s2.close().await;

    let restarted2 = ProjectScheduler::new(dir2.path(), dispatcher2.clone());
    restarted2.tick(job2.due_at.unwrap() + 1).await.unwrap();
    assert_eq!(dispatcher2.admitted_requests().len(), 1);
    assert_eq!(
        restarted2.list("chat").await.unwrap()[0].status,
        ScheduleStatus::Completed
    );

    // Case 3: Crash AFTER admission with interrupted run -> fails without re-admitting.
    let dir3 = tempfile::tempdir().unwrap();
    let dispatcher3 = Arc::new(MockDispatcher::new());
    let s3 = ProjectScheduler::new(dir3.path(), dispatcher3.clone());
    let job3 = s3
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Interrupted run".into(),
                delay_seconds: Some(10.0),
                every_seconds: Some(60.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    s3.tick(job3.due_at.unwrap()).await.unwrap();
    dispatcher3.settle_request(
        "chat",
        &occurrence_request_id(&job3),
        RunOutcomeStatus::Interrupted,
        Some("Codeberg stopped before this turn finished."),
    );
    s3.close().await;

    let restarted3 = ProjectScheduler::new(dir3.path(), dispatcher3.clone());
    restarted3
        .tick(job3.due_at.unwrap() + 600_000)
        .await
        .unwrap();
    assert_eq!(dispatcher3.admitted_requests().len(), 1);
    let failed = &restarted3.list("chat").await.unwrap()[0];
    assert_eq!(failed.status, ScheduleStatus::Failed);
    assert!(failed
        .error
        .as_deref()
        .unwrap()
        .contains("Codeberg stopped"));
}

#[tokio::test]
async fn honors_deleted_chat_conflict_retry_maintenance_gate_and_tool_outcomes() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    let allow_dispatch = Arc::new(AtomicBool::new(false));
    let gate = allow_dispatch.clone();

    let scheduler = ProjectScheduler::new(dir.path(), dispatcher.clone())
        .with_can_dispatch(Arc::new(move || gate.load(Ordering::Acquire)));

    // Maintenance gate blocks dispatch.
    let job = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Wait for gate".into(),
                delay_seconds: Some(5.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    scheduler.tick(job.due_at.unwrap() + 1).await.unwrap();
    assert!(dispatcher.admitted_requests().is_empty());

    // 409 conflict resets status back to scheduled for retry.
    allow_dispatch.store(true, Ordering::Release);
    dispatcher.set_conflict_once();
    scheduler.tick(job.due_at.unwrap() + 2).await.unwrap();
    assert_eq!(
        scheduler.list("chat").await.unwrap()[0].status,
        ScheduleStatus::Scheduled
    );

    // Deleted chat cancels schedule without resurrecting it.
    dispatcher.mark_chat_deleted("chat");
    scheduler.tick(job.due_at.unwrap() + 3).await.unwrap();
    let cancelled = &scheduler.list("chat").await.unwrap()[0];
    assert_eq!(cancelled.status, ScheduleStatus::Cancelled);
    assert_eq!(cancelled.error.as_deref(), Some("The chat was deleted."));

    // Tool-triggered schedule waits for source run and embeds tool outcome or fails if uncertain.
    dispatcher.insert_run(
        "chat-tool",
        Some("src"),
        RunSnapshot {
            id: "src-run".into(),
            status: RunOutcomeStatus::Completed,
            error: None,
            selection: None,
            tools: vec![ToolOutcome {
                id: "tool-1".into(),
                name: "external_job".into(),
                state: "completed".into(),
                output: Some(json!({"result": "ready"})),
                error: None,
            }],
        },
    );

    let owner = ScheduleOwner {
        chat_id: "chat-tool".into(),
        source_run_id: "src-run".into(),
        selection: None,
    };
    let after_ok = scheduler
        .create(
            owner.clone(),
            ScheduleInput {
                prompt: "Review tool".into(),
                after_tool_call_id: Some("tool-1".into()),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();
    let after_missing = scheduler
        .create(
            owner,
            ScheduleInput {
                prompt: "Do not guess".into(),
                after_tool_call_id: Some("unknown-tool".into()),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();

    scheduler.tick(BASE_NOW_MS + 100).await.unwrap();
    let admitted = dispatcher.admitted_requests();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].schedule_id, after_ok.id);
    assert!(admitted[0].prompt.contains("ready"));

    // Complete after_ok's turn so chat-tool is idle, then tick to evaluate after_missing.
    dispatcher.settle_request(
        "chat-tool",
        &occurrence_request_id(&after_ok),
        RunOutcomeStatus::Completed,
        None,
    );
    scheduler.tick(BASE_NOW_MS + 200).await.unwrap();

    let jobs = scheduler.list("chat-tool").await.unwrap();
    assert_eq!(
        jobs.iter().find(|j| j.id == after_ok.id).unwrap().status,
        ScheduleStatus::Completed
    );

    let missing_job = jobs.into_iter().find(|j| j.id == after_missing.id).unwrap();
    assert_eq!(missing_job.status, ScheduleStatus::Failed);
    assert!(missing_job.error.as_deref().unwrap().contains("outcome"));
    assert_eq!(dispatcher.admitted_requests().len(), 1);
}

#[tokio::test]
async fn wakes_early_when_waited_on_background_jobs_finish_and_sleeps_while_active() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    dispatcher.set_auto_complete(RunOutcomeStatus::Completed, None);

    let scheduler = ProjectScheduler::new(dir.path(), dispatcher.clone());
    // Mark background store initialized so seeded running jobs represent live jobs in this test.
    scheduler
        .background()
        .initialize(BASE_NOW_MS)
        .await
        .unwrap();

    let slow = seed_background_job(dir.path(), "chat", "slow", BackgroundJobStatus::Running);
    let done = seed_background_job(dir.path(), "chat", "fast", BackgroundJobStatus::Completed);

    let wake = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Read reports".into(),
                delay_seconds: Some(3600.0),
                background_job_ids: Some(vec![slow.id.clone(), done.id.clone()]),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();

    // Still running: stays asleep before due_at.
    scheduler.tick(BASE_NOW_MS + 5_000).await.unwrap();
    assert!(dispatcher.admitted_requests().is_empty());

    // Finish the slow job: wakes early before due_at!
    let mut finished = slow.clone();
    finished.status = BackgroundJobStatus::Completed;
    finished.finished_at = Some(BASE_NOW_MS + 6_000);
    finished.output = Some(json!({"secret": "omit-from-snapshot"}));
    scheduler.background().write(&finished).unwrap();

    scheduler.tick(BASE_NOW_MS + 6_000).await.unwrap();
    let admitted = dispatcher.admitted_requests();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].schedule_id, wake.id);
    assert!(admitted[0].prompt.contains("Woke early"));
    assert!(!admitted[0].prompt.contains("omit-from-snapshot"));

    // Deleted background job record also triggers early wake with "missing" snapshot.
    let gone = seed_background_job(dir.path(), "chat", "gone", BackgroundJobStatus::Running);
    let wake_gone = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Check gone".into(),
                delay_seconds: Some(3600.0),
                background_job_ids: Some(vec![gone.id.clone()]),
                ..Default::default()
            },
            BASE_NOW_MS + 10_000,
        )
        .await
        .unwrap();
    fs::remove_file(
        dir.path()
            .join(".jobs")
            .join("chat")
            .join(format!("{}.json", gone.id)),
    )
    .unwrap();

    scheduler.tick(BASE_NOW_MS + 11_000).await.unwrap();
    let admitted = dispatcher.admitted_requests();
    assert_eq!(admitted.len(), 2);
    assert_eq!(admitted[1].schedule_id, wake_gone.id);
    assert!(admitted[1].prompt.contains("\"status\":\"missing\""));
}

#[tokio::test]
async fn background_recovery_interrupts_unfinished_jobs_preserves_terminal_bytes_and_cancels_live()
{
    let dir = tempfile::tempdir().unwrap();
    let running = seed_background_job(dir.path(), "chat", "running", BackgroundJobStatus::Running);
    let cancelling = seed_background_job(
        dir.path(),
        "chat",
        "cancelling",
        BackgroundJobStatus::Cancelling,
    );
    let completed = seed_background_job(
        dir.path(),
        "chat",
        "completed",
        BackgroundJobStatus::Completed,
    );
    let failed = seed_background_job(dir.path(), "chat", "failed", BackgroundJobStatus::Failed);
    let other_chat =
        seed_background_job(dir.path(), "other", "running", BackgroundJobStatus::Running);

    let completed_path = dir
        .path()
        .join(".jobs/chat")
        .join(format!("{}.json", completed.id));
    let completed_before = fs::read(&completed_path).unwrap();

    let store = BackgroundStore::new(dir.path());
    let recovered = store.recover(BASE_NOW_MS + 5_000).await.unwrap();
    assert_eq!(recovered.len(), 3);

    // Terminal bytes are completely untouched.
    assert_eq!(fs::read(&completed_path).unwrap(), completed_before);

    // Unfinished records became interrupted with uncertain-outcome error.
    let rec_running = store.get("chat", &running.id).await.unwrap();
    assert_eq!(rec_running.status, BackgroundJobStatus::Interrupted);
    assert!(rec_running.error.as_deref().unwrap().contains("uncertain"));
    assert_eq!(rec_running.finished_at, Some(BASE_NOW_MS + 5_000));

    let rec_cancelling = store.get("chat", &cancelling.id).await.unwrap();
    assert_eq!(rec_cancelling.status, BackgroundJobStatus::Interrupted);

    let rec_other = store.get("other", &other_chat.id).await.unwrap();
    assert_eq!(rec_other.status, BackgroundJobStatus::Interrupted);

    // Second recovery pass is idempotent (0 modified).
    assert!(store.recover(BASE_NOW_MS + 6_000).await.unwrap().is_empty());

    // Public status mapping and chat-scoped listing.
    assert_eq!(
        background_public_status(BackgroundJobStatus::Cancelling),
        ScheduleStatus::Running
    );
    assert_eq!(
        background_public_status(BackgroundJobStatus::Interrupted),
        ScheduleStatus::Failed
    );
    assert_eq!(store.list("chat").await.unwrap().len(), 4);
    assert_eq!(store.list("other").await.unwrap().len(), 1);
    assert_eq!(store.list_all().await.unwrap().len(), 5);

    // Cancelling an already terminal job leaves it unchanged.
    let unchanged = store.cancel("chat", &failed.id).await.unwrap();
    assert_eq!(unchanged.status, BackgroundJobStatus::Failed);

    // Live job cancellation signals abort hook and transitions to Cancelling.
    let live = seed_background_job(dir.path(), "chat", "live", BackgroundJobStatus::Running);
    let aborted_count = Arc::new(AtomicUsize::new(0));
    let hook_counter = aborted_count.clone();
    store.register_active(
        "chat",
        &live.id,
        Arc::new(move || {
            hook_counter.fetch_add(1, Ordering::SeqCst);
        }),
    );
    assert!(store.has_active("chat"));

    let cancelling_live = store.cancel("chat", &live.id).await.unwrap();
    assert_eq!(cancelling_live.status, BackgroundJobStatus::Cancelling);
    assert_eq!(aborted_count.load(Ordering::SeqCst), 1);

    store.unregister_active(&live.id);
    assert!(!store.has_active("chat"));
}

#[tokio::test]
async fn graceful_shutdown_drains_in_flight_tick_and_exposes_busy_flag() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    dispatcher.set_admit_gate(entered.clone(), release.clone());

    let scheduler = Arc::new(ProjectScheduler::new(dir.path(), dispatcher.clone()));
    let job = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Slow admit".into(),
                delay_seconds: Some(5.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();

    let tick_scheduler = scheduler.clone();
    let due = job.due_at.unwrap();
    let tick_task = tokio::spawn(async move { tick_scheduler.tick(due).await });

    entered.notified().await;
    assert!(scheduler.busy());

    let close_scheduler = scheduler.clone();
    let close_task = tokio::spawn(async move { close_scheduler.close().await });
    tokio::task::yield_now().await;
    assert!(!close_task.is_finished());

    release.notify_one();
    tick_task.await.unwrap().unwrap();
    close_task.await.unwrap();

    assert!(scheduler.is_closed());
    assert!(!scheduler.busy());

    // Creating after close is rejected cleanly with 503.
    let err = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Too late".into(),
                delay_seconds: Some(5.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap_err();
    assert_eq!(err.status(), 503);

    // Cancel-and-abort helper works for an active running schedule on a live scheduler.
    let live_scheduler = ProjectScheduler::new(dir.path(), dispatcher.clone());
    let (cancelled, stopping) = live_scheduler
        .cancel_and_abort("chat", &job.id)
        .await
        .unwrap();
    assert_eq!(cancelled.status, ScheduleStatus::Cancelled);
    assert!(stopping);
    assert_eq!(
        dispatcher.aborted_requests(),
        vec![("chat".into(), format!("{}-0", job.id))]
    );
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_symlinks_and_discovers_pending_queues_via_project_catalog() {
    let home = tempfile::tempdir().unwrap();
    let ids = [
        "p-0000000000000001",
        "p-0000000000000002",
        "p-0000000000000003",
    ];
    let projects: Vec<Value> = ids
        .iter()
        .map(|id| json!({"id": id, "name": id, "roots": [{"key": "repo", "root": home.path()}]}))
        .collect();
    fs::write(
        home.path().join("projects.json"),
        json!({"version": 1, "projects": projects, "legacyId": "", "defaultId": ids[0]})
            .to_string(),
    )
    .unwrap();

    let sessions_0 = home
        .path()
        .join("projects")
        .join(ids[0])
        .join("web-sessions");
    let sessions_1 = home
        .path()
        .join("projects")
        .join(ids[1])
        .join("web-sessions");
    let sessions_2 = home
        .path()
        .join("projects")
        .join(ids[2])
        .join("web-sessions");

    // Project 0: schedule created via Rust scheduler.
    let dispatcher = Arc::new(MockDispatcher::new());
    let scheduler = ProjectScheduler::new(&sessions_0, dispatcher);
    scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Queued".into(),
                delay_seconds: Some(30.0),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();

    // Project 1: background job only.
    seed_background_job(&sessions_1, "chat", "bg", BackgroundJobStatus::Completed);

    // Project 2: symlinked queue.json (must fail discovery and fail ScheduleStore read/write).
    fs::create_dir_all(sessions_2.join(".schedules")).unwrap();
    symlink(
        home.path().join("projects.json"),
        sessions_2.join(".schedules/queue.json"),
    )
    .unwrap();

    let discovery = discover_pending_queues(home.path()).unwrap();
    assert_eq!(discovery.pending, vec![ids[0], ids[1]]);
    assert_eq!(discovery.failed, vec![ids[2]]);

    let unsafe_scheduler = ProjectScheduler::new(&sessions_2, Arc::new(MockDispatcher::new()));
    assert!(unsafe_scheduler.list_all().await.is_err());

    // Symlinked background job file is also rejected by BackgroundStore.
    let bg_dir = sessions_1.join(".jobs/chat");
    let fake_id = "0123456789abcdef0123456789abcdef";
    symlink(
        home.path().join("projects.json"),
        bg_dir.join(format!("{fake_id}.json")),
    )
    .unwrap();
    let bg_store = BackgroundStore::new(&sessions_1);
    assert!(bg_store.get("chat", fake_id).await.is_err());
}

#[tokio::test]
async fn tolerates_transient_background_read_errors_before_due_time() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    dispatcher.set_auto_complete(RunOutcomeStatus::Completed, None);

    let scheduler = ProjectScheduler::new(dir.path(), dispatcher.clone());
    scheduler
        .background()
        .initialize(BASE_NOW_MS)
        .await
        .unwrap();

    let bg = seed_background_job(dir.path(), "chat", "flaky", BackgroundJobStatus::Running);
    let wake = scheduler
        .create(
            default_owner(),
            ScheduleInput {
                prompt: "Check flaky".into(),
                delay_seconds: Some(60.0),
                background_job_ids: Some(vec![bg.id.clone()]),
                ..Default::default()
            },
            BASE_NOW_MS,
        )
        .await
        .unwrap();

    // Corrupt the background job file before due_at: must stay scheduled, not fail.
    let bg_path = dir
        .path()
        .join(".jobs/chat")
        .join(format!("{}.json", bg.id));
    fs::write(&bg_path, "{broken json").unwrap();

    scheduler.tick(wake.due_at.unwrap() - 1).await.unwrap();
    assert!(dispatcher.admitted_requests().is_empty());
    assert_eq!(
        scheduler.list("chat").await.unwrap()[0].status,
        ScheduleStatus::Scheduled
    );

    // Restore valid record and tick at due_at: dispatches normally.
    scheduler.background().write(&bg).unwrap();
    scheduler.tick(wake.due_at.unwrap()).await.unwrap();
    assert_eq!(dispatcher.admitted_requests().len(), 1);
}

#[tokio::test]
async fn periodic_timer_dispatches_due_schedule_without_browser_traffic() {
    let dir = tempfile::tempdir().unwrap();
    let dispatcher = Arc::new(MockDispatcher::new());
    dispatcher.set_auto_complete(RunOutcomeStatus::Completed, None);

    let scheduler = Arc::new(ProjectScheduler::new(dir.path(), dispatcher.clone()));
    scheduler
        .create_now(
            default_owner(),
            ScheduleInput {
                prompt: "Background wake".into(),
                delay_seconds: Some(0.005),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    scheduler
        .start_with_interval(std::time::Duration::from_millis(15))
        .await;

    let mut admitted = false;
    for _ in 0..40 {
        if !dispatcher.admitted_requests().is_empty() {
            admitted = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }

    scheduler.close().await;
    assert!(admitted);
    assert_eq!(dispatcher.admitted_requests().len(), 1);
}
