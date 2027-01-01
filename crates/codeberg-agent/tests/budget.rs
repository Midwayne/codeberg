use std::collections::HashSet;
use std::sync::Arc;

use codeberg_agent::budget::{
    archive_and_compact, clear_old_tool_results, clear_plan, compact_request_with_checkpoint,
    context_report, context_snapshot, estimate_tokens, evaluate_compaction, fingerprint_message,
    profile_for, profile_for_env, request_limits, split_request, BudgetError, BudgetMessage,
    BudgetPart, BudgetRequest, BudgetRole, BudgetToolOutput, CacheStrategy, ClearOptions,
    CompactionDecision, ContextUsageReport, ModelUsage, RequestCheckpoints, RequestUsage,
    ResultState, SystemDescription, CLEAR_BLOCK, KEEP_RESULTS, MIN_CLEAR_CHARS,
};
use codeberg_agent::context::{spill_preview, ContextStore};
use serde_json::json;
use tempfile::tempdir;

fn text_msg(role: BudgetRole, text: &str) -> BudgetMessage {
    BudgetMessage {
        role,
        content: vec![BudgetPart::Text { text: text.into() }],
        provider_options: None,
    }
}

fn tool_msg(call_id: &str, name: &str, output: BudgetToolOutput) -> BudgetMessage {
    BudgetMessage {
        role: BudgetRole::Tool,
        content: vec![BudgetPart::ToolResult {
            tool_call_id: call_id.into(),
            tool_name: name.into(),
            output,
        }],
        provider_options: None,
    }
}

#[test]
fn profiles_limits_and_cache_hint_independent_fingerprints() {
    let opus = profile_for("anthropic:claude-opus-4");
    assert_eq!(opus.context_window, 1_000_000);
    assert_eq!(opus.working_window, Some(200_000));
    assert_eq!(opus.cache, CacheStrategy::Anthropic);

    let req = BudgetRequest {
        max_output_tokens: Some(16_384),
        ..Default::default()
    };
    let limits = request_limits(&req, &opus);
    assert_eq!(limits.window, 200_000);
    assert_eq!(limits.reserve, 16_384);
    assert_eq!(limits.ceiling, 170_000 - 16_384);

    // UTF-16 code-unit rounding matches JS history-tokens.ts (emoji = 2 UTF-16 units).
    assert_eq!(estimate_tokens("abcd"), 1);
    assert_eq!(estimate_tokens("abcde"), 2);
    assert_eq!(estimate_tokens("😀😀😀"), 2);

    let base = BudgetMessage {
        role: BudgetRole::System,
        content: vec![BudgetPart::Text {
            text: "rules".into(),
        }],
        provider_options: Some(json!({ "anthropic": { "cacheControl": { "type": "ephemeral" } } })),
    };
    let plain = text_msg(BudgetRole::System, "rules");
    assert_eq!(fingerprint_message(&base), fingerprint_message(&plain));

    let different = BudgetMessage {
        provider_options: Some(json!({ "anthropic": { "thinking": { "type": "enabled" } } })),
        ..plain.clone()
    };
    assert_ne!(fingerprint_message(&different), fingerprint_message(&plain));
}

#[test]
fn request_usage_calibrates_exact_prefixes_only() {
    let mut usage = RequestUsage::default();
    let req1 = BudgetRequest {
        prompt: vec![text_msg(BudgetRole::User, "hello world")],
        tools: vec![json!({ "name": "grep" })],
        ..Default::default()
    };

    usage.record(
        &req1,
        &ModelUsage {
            input_total: Some(1_000),
            ..Default::default()
        },
    );

    let mut req2 = req1.clone();
    req2.prompt
        .push(text_msg(BudgetRole::Assistant, &"a".repeat(400)));
    let calibrated = usage.estimate(&req2);
    assert!(calibrated > 1_100);

    // Changing tool schemas invalidates anchor reuse.
    let mut req_diff_tools = req2.clone();
    req_diff_tools.tools.push(json!({ "name": "read_file" }));
    assert!(usage.estimate(&req_diff_tools) < 500);
}

#[tokio::test]
async fn clear_plan_and_clearing_preserve_recent_recovery_kept_and_spilled_paths() {
    let dir = tempdir().unwrap();
    let store = ContextStore::open(dir.path().join("ctx")).unwrap();

    let mut prompt = vec![text_msg(BudgetRole::User, "turn 1")];
    let big = "x".repeat(MIN_CLEAR_CHARS + 200);
    let total_earlier = KEEP_RESULTS + 2;

    for i in 0..total_earlier {
        prompt.push(tool_msg(
            &format!("e{i}"),
            "grep",
            BudgetToolOutput::Text { value: big.clone() },
        ));
    }

    prompt.push(text_msg(BudgetRole::User, "turn 2"));
    let total_current = KEEP_RESULTS + CLEAR_BLOCK;

    let mut spilled_file = String::new();

    for i in 0..total_current {
        let name = if i == 1 { "context_read" } else { "grep" };
        let output = if i == 0 {
            let file = store.write_tool_output("grep", &big).await.unwrap();
            spilled_file = file.to_string_lossy().into_owned();
            BudgetToolOutput::Text {
                value: spill_preview(&spilled_file, &big, 600, 600, None),
            }
        } else {
            BudgetToolOutput::Text { value: big.clone() }
        };
        prompt.push(tool_msg(&format!("c{i}"), name, output));
    }

    let mut keep = HashSet::new();
    keep.insert("e0".to_owned());
    let options = ClearOptions {
        earlier: Some(true),
        current_turn: true,
        keep,
        release: HashSet::new(),
    };

    let plan = clear_plan(&prompt, &options);
    // e0 is explicitly kept; e1 clears automatically; newest KEEP_RESULTS of earlier stay.
    assert!(!plan[0]);
    assert!(plan[1]);
    assert!(!plan[total_earlier - 1]);

    // Current turn: c0 clears (reuses spilled path), c1 is recovery tool so stays verbatim.
    assert!(plan[total_earlier]);
    assert!(!plan[total_earlier + 1]);
    assert!(!plan[plan.len() - 1]);

    let req = BudgetRequest {
        prompt,
        ..Default::default()
    };
    let cleared = clear_old_tool_results(&req, &store, &options)
        .await
        .unwrap();

    if let BudgetPart::ToolResult {
        output: BudgetToolOutput::Text { value },
        ..
    } = &cleared.prompt[1 + total_earlier + 1].content[0]
    {
        assert!(value.starts_with("[cleared grep result:"));
        assert!(value.contains(&spilled_file));
    } else {
        panic!("expected cleared text pointer for c0");
    }

    let report = context_report(
        &cleared,
        &profile_for("openai:gpt-4.1"),
        "gpt-4.1",
        &SystemDescription::default(),
        None,
    );
    assert!(report.counts.cleared >= 2);
    assert_eq!(report.estimated, report.breakdown.total());

    let snap = context_snapshot(
        &cleared.prompt,
        report.window,
        report.ceiling,
        report.estimated,
        &options.keep,
    );
    assert!(snap.results[0].kept);
    assert!(snap.results.iter().any(|r| r.state == ResultState::Cleared));
}

#[tokio::test]
async fn compaction_thresholds_splitting_and_archiving() {
    assert_eq!(
        evaluate_compaction(40, 100),
        CompactionDecision::WithinBudget
    );
    assert_eq!(
        evaluate_compaction(60, 100),
        CompactionDecision::ClearEarlier
    );
    assert_eq!(
        evaluate_compaction(80, 100),
        CompactionDecision::ClearCurrentTurn
    );
    assert_eq!(
        evaluate_compaction(95, 100),
        CompactionDecision::SummarySoon
    );
    assert_eq!(
        evaluate_compaction(101, 100),
        CompactionDecision::CompactNow
    );

    let dir = tempdir().unwrap();
    let store = ContextStore::open(dir.path().join("ctx")).unwrap();

    let single_turn = BudgetRequest {
        prompt: vec![
            text_msg(BudgetRole::System, "sys"),
            text_msg(BudgetRole::User, "only turn"),
        ],
        ..Default::default()
    };
    let err = archive_and_compact(
        &single_turn,
        &profile_for("anthropic:claude-haiku-4"),
        Some(500),
        &store,
        |_, _| async { Ok("summary".into()) },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, BudgetError::ContextExceeded));
    assert_eq!(err.code(), "context_budget_exceeded");

    let body = vec![
        text_msg(BudgetRole::User, "old q"),
        text_msg(BudgetRole::Assistant, "old a"),
        text_msg(BudgetRole::User, "new q"),
    ];
    let split = split_request(&body, 1_000);
    assert_eq!(split.older.len(), 2);
    assert_eq!(split.recent.len(), 1);

    let multi = BudgetRequest {
        prompt: vec![
            text_msg(BudgetRole::System, "sys"),
            text_msg(BudgetRole::User, &"old question ".repeat(40)),
            text_msg(BudgetRole::Assistant, &"old answer ".repeat(40)),
            text_msg(BudgetRole::User, "latest question"),
        ],
        ..Default::default()
    };
    let compacted = archive_and_compact(
        &multi,
        &profile_for("anthropic:claude-haiku-4"),
        Some(250),
        &store,
        |transcript, _| async move {
            assert!(transcript.contains("old question"));
            Ok("Key facts preserved.".into())
        },
    )
    .await
    .unwrap();

    let marker_text = match &compacted.prompt[1].content[0] {
        BudgetPart::Text { text } => text.as_str(),
        other => panic!("expected marker text part, got {other:?}"),
    };
    assert!(marker_text.contains("<conversation_summary>"));
    assert!(marker_text.contains("<history_file>"));
}

#[test]
fn profile_for_env_and_usage_report_skip_none_serialization() {
    let overridden = profile_for_env("anthropic:claude-opus-4", |key| match key {
        "CODEBERG_CONTEXT_WINDOW" => Some("300000".to_owned()),
        "CODEBERG_CONTEXT_BUDGET" => Some("150000.9".to_owned()),
        _ => None,
    });
    assert_eq!(overridden.context_window, 300_000);
    assert_eq!(overridden.working_window, Some(150_000));

    let ignored = profile_for_env("anthropic:claude-haiku-4", |key| match key {
        "CODEBERG_CONTEXT_WINDOW" => Some("0".to_owned()),
        "CODEBERG_CONTEXT_BUDGET" => Some("-50".to_owned()),
        _ => None,
    });
    assert_eq!(ignored.context_window, 200_000);
    assert_eq!(ignored.working_window, Some(200_000));

    let usage = ContextUsageReport {
        input: Some(123),
        cache_read: None,
        cache_write: None,
        output: Some(45),
    };
    let value = serde_json::to_value(&usage).unwrap();
    let obj = value.as_object().unwrap();
    assert_eq!(obj.get("input"), Some(&json!(123)));
    assert_eq!(obj.get("output"), Some(&json!(45)));
    assert!(!obj.contains_key("cacheRead"));
    assert!(!obj.contains_key("cacheWrite"));
}

#[tokio::test]
async fn request_checkpoints_restore_chained_passes_and_invalidate_missing_archives() {
    let dir = tempdir().unwrap();
    let store = Arc::new(ContextStore::open(dir.path().join("ctx")).unwrap());
    let checkpoints = RequestCheckpoints::new(Arc::clone(&store), "anthropic:claude-haiku-4");
    let other_policy = RequestCheckpoints::new(Arc::clone(&store), "openai:gpt-5");

    let base = BudgetRequest {
        prompt: vec![
            text_msg(BudgetRole::System, "sys"),
            text_msg(BudgetRole::User, &"old q ".repeat(40)),
            text_msg(BudgetRole::Assistant, &"old a ".repeat(40)),
            text_msg(BudgetRole::User, "latest question"),
        ],
        ..Default::default()
    };

    let compacted = compact_request_with_checkpoint::<BudgetError, _, _>(
        &base,
        &profile_for("anthropic:claude-haiku-4"),
        Some(250),
        store.as_ref(),
        |_, _| async { Ok("Summary one.".to_owned()) },
    )
    .await
    .unwrap();
    let cp = compacted.checkpoint.expect("checkpoint produced");
    checkpoints.save(&base, &cp).await;

    // Subsequent step extending the same prefix restores the cached summary.
    let mut next_step = base.clone();
    next_step
        .prompt
        .push(text_msg(BudgetRole::Assistant, "follow-up answer"));
    let restored = checkpoints.restore(&next_step).await;
    assert_eq!(restored.prompt.len(), 4);
    let marker = match &restored.prompt[1].content[0] {
        BudgetPart::Text { text } => text.as_str(),
        other => panic!("expected restored summary text, got {other:?}"),
    };
    assert!(marker.contains("Summary one."));

    // Different policy hash does not reuse checkpoints.
    let untouched = other_policy.restore(&next_step).await;
    assert_eq!(untouched.prompt.len(), next_step.prompt.len());

    // Removing the referenced archive file invalidates the checkpoint safely.
    for entry in std::fs::read_dir(store.root().join("history")).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let invalidated = checkpoints.restore(&next_step).await;
    assert_eq!(invalidated.prompt.len(), next_step.prompt.len());
}
