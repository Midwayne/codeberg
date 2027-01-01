#![cfg(unix)]

use codeberg_d::local_views::canvas::{CanvasService, CanvasSettings};
use codeberg_d::local_views::extensions::{
    list_extensions, parse_skill_document, preview_skill_files, ExtensionsQuery,
};
use codeberg_d::local_views::learning::{
    export_dataset, export_dataset_jsonl, read_codebase_study_status, read_conversation_feedback,
    read_dreaming_dashboard, read_evaluation_report, read_evaluations_dashboard,
    read_knowledge_findings, read_learning_settings, read_learning_status, read_review_candidate,
    read_review_dashboard,
};
use codeberg_d::local_views::metadata::{
    format_web_title, resolve_meta, resolve_usage_csv, resolve_usage_report, MetaRequest,
    UsageQuery,
};
use codeberg_d::local_views::themes::{
    read_theme_state, save_theme_state, validate_generate_request, ThemeRouteTarget,
    THEME_GENERATE_PATH,
};
use codeberg_d::local_views::{read_bounded_file, DEFAULT_JSON_LIMIT};
use codeberg_d::ModelCatalog;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;

fn write_file(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }

    fs::write(path, contents).unwrap();
}

fn sample_scene(name: &str, revision: u64) -> Value {
    json!({
        "type": "excalidraw",
        "version": 2,
        "source": "codeberg",
        "name": name,
        "elements": [
            {
                "id": "box-1",
                "type": "rectangle",
                "x": 10,
                "y": 20,
                "width": 120,
                "height": 60,
                "angle": 0,
                "strokeWidth": 2,
                "opacity": 100,
                "groupIds": [],
                "version": 1,
                "isDeleted": false,
                "text": "API"
            },
            {
                "id": "arrow-1",
                "type": "arrow",
                "x": 130,
                "y": 50,
                "width": 80,
                "height": 0,
                "angle": 0,
                "strokeWidth": 2,
                "opacity": 100,
                "groupIds": [],
                "version": 1,
                "isDeleted": false,
                "points": [[0, 0], [80, 0]],
                "startBinding": { "elementId": "box-1", "focus": 0, "gap": 8 },
                "endBinding": { "elementId": "box-2", "focus": 0, "gap": 8 }
            }
        ],
        "appState": {
            "viewBackgroundColor": "#ffffff",
            "gridSize": 20,
            "collaborators": ["should-be-stripped"],
            "selectedElementIds": { "box-1": true }
        },
        "files": {},
        "revision": revision,
        "updatedAt": "2027-01-01T00:00:00.000Z"
    })
}

fn sample_catalog() -> ModelCatalog {
    serde_json::from_value(json!({
        "models": [
            {
                "key": "anthropic:claude-sonnet-4",
                "model": "anthropic:claude-sonnet-4",
                "provider": "anthropic",
                "efforts": ["low", "medium", "high"]
            },
            {
                "key": "openai:fast-alias",
                "model": "openai:gpt-5-mini",
                "provider": "openai",
                "efforts": ["provider-default", "low"]
            }
        ],
        "decisionModels": [],
        "decisions": null,
        "chat": { "key": "anthropic:claude-sonnet-4", "effort": "medium" },
        "learning": { "key": "anthropic:claude-sonnet-4", "effort": "low" }
    }))
    .unwrap()
}

#[test]
fn skills_and_mcp_precedence_disabled_state_and_preview() {
    let dir = TempDir::new().unwrap();
    let user_home = dir.path().join("home");
    let codeberg_home = dir.path().join("codeberg");
    let project_home = dir.path().join("project");
    let repo_root = dir.path().join("repo");

    // Global skill in ~/.agents/skills overridden by ~/.codeberg/skills and project skills.
    write_file(
        &user_home.join(".agents/skills/shared/SKILL.md"),
        "---\nname: shared\ndescription: from agents\n---\nBody",
    );
    write_file(
        &codeberg_home.join("skills/shared/SKILL.md"),
        "---\nname: shared\ndescription: from global codeberg\n---\nBody",
    );
    write_file(
        &project_home.join("skills/shared/SKILL.md"),
        "---\nname: shared\ndescription: from project\n---\nBody",
    );
    write_file(
        &codeberg_home.join("skills/global-only/SKILL.md"),
        "# Heading\n\nFallback paragraph description for global skill.\n",
    );
    write_file(
        &project_home.join("skills-disabled.json"),
        r#"{"disabled": ["global-only"]}"#,
    );

    // MCP precedence: global -> repo/.cursor -> repo/.codeberg -> project.
    write_file(
        &codeberg_home.join("mcp.json"),
        r#"{
            "mcpServers": {
                "alpha": { "command": "node", "args": ["global.js"] },
                "override-me": { "command": "node", "args": ["global.js"] },
                "disabled-in-file": { "command": "node", "disabled": true }
            }
        }"#,
    );
    write_file(
        &repo_root.join(".cursor/mcp.json"),
        r#"{
            "servers": {
                "repo-sse": { "url": "https://example.test/api/sse" }
            },
            "mcpServers": {
                "override-me": { "url": "https://example.test/mcp" }
            }
        }"#,
    );
    write_file(
        &project_home.join("mcp.json"),
        r#"{
            "mcpServers": {
                "proj-only": { "command": "python3", "args": ["${workspaceFolder}/srv.py"] }
            }
        }"#,
    );
    write_file(
        &project_home.join("mcp-disabled.json"),
        r#"{"disabled": ["alpha"]}"#,
    );

    let query = ExtensionsQuery {
        user_home: user_home.clone(),
        codeberg_home: codeberg_home.clone(),
        project_home: Some(project_home.clone()),
        indexed_roots: vec![repo_root.clone()],
        cwd: repo_root.clone(),
        env: BTreeMap::new(),
    };

    let listing = list_extensions(&query, None).unwrap();

    assert!(listing.mcp_enabled);
    assert!(listing.warnings.is_empty());

    // Skills: project overrides global; disabled skill stays listed with enabled=false.
    let shared = listing.skills.iter().find(|s| s.name == "shared").unwrap();
    assert_eq!(shared.description, "from project");
    assert_eq!(shared.scope, "project");
    assert!(shared.enabled);

    let global_only = listing
        .skills
        .iter()
        .find(|s| s.name == "global-only")
        .unwrap();
    assert_eq!(
        global_only.description,
        "Fallback paragraph description for global skill."
    );
    assert_eq!(global_only.scope, "global");
    assert!(!global_only.enabled);

    // MCPs: enabled servers first, disabled servers after; file-level disabled omitted.
    assert!(listing.mcps.iter().all(|m| m.name != "disabled-in-file"));

    let override_me = listing
        .mcps
        .iter()
        .find(|m| m.name == "override-me")
        .unwrap();
    assert_eq!(override_me.kind, "http");
    assert_eq!(override_me.scope, "repository");
    assert!(override_me.enabled);

    let repo_sse = listing.mcps.iter().find(|m| m.name == "repo-sse").unwrap();
    assert_eq!(repo_sse.kind, "sse");
    assert_eq!(repo_sse.scope, "repository");

    let proj_only = listing.mcps.iter().find(|m| m.name == "proj-only").unwrap();
    assert_eq!(proj_only.scope, "project");
    assert!(proj_only.enabled);

    let alpha = listing.mcps.iter().find(|m| m.name == "alpha").unwrap();
    assert_eq!(alpha.scope, "global");
    assert!(!alpha.enabled);

    // Disabled flag turns off MCPs completely.
    let mut off_query = query.clone();
    off_query
        .env
        .insert("CODEBERG_MCP_USE".into(), "false".into());
    let off_listing = list_extensions(&off_query, None).unwrap();
    assert!(!off_listing.mcp_enabled);
    assert!(off_listing.mcps.is_empty());

    // Cancellation stops discovery cleanly.
    let cancel = AtomicBool::new(true);
    let err = list_extensions(&query, Some(&cancel)).unwrap_err();
    assert_eq!(err.code, "cancelled");

    // Preview validates filenames, duplicate names, and SKILL.md frontmatter rules.
    let preview = preview_skill_files(&json!({
        "files": [
            { "filename": "alpha.md", "content": "A useful alpha skill." },
            { "filename": "dir/SKILL.md", "content": "Missing name frontmatter." },
            { "filename": "dup.md", "content": "---\nname: alpha\ndescription: Duplicate\n---\n" },
            { "filename": "notes.txt", "content": "Not markdown" }
        ]
    }))
    .unwrap();

    assert_eq!(preview.len(), 4);
    assert_eq!(preview[0].name.as_deref(), Some("alpha"));
    assert_eq!(preview[0].error, None);
    assert!(preview[1].error.is_some());
    assert!(preview[2].error.as_deref().unwrap().contains("same name"));
    assert!(preview[3].error.as_deref().unwrap().contains(".md"));

    // YAML alias rejection in skill documents.
    let aliased = parse_skill_document(
        "---\nbase: &a hi\nname: *a\ndescription: desc\n---\nFallback body",
        "fallback-dir",
    )
    .unwrap();
    assert_eq!(aliased.name, "fallback-dir");
    assert_eq!(aliased.description, "Fallback body");
}

#[test]
fn canvas_settings_revision_checks_etag_and_project_isolation() {
    let dir = TempDir::new().unwrap();
    let project_a = CanvasService::new(dir.path().join("project-a/canvas"), false);
    let project_b = CanvasService::new(dir.path().join("project-b/canvas"), false);

    assert_eq!(
        project_a.settings().unwrap(),
        CanvasSettings { enabled: false }
    );
    assert_eq!(project_a.get_scene("chat_1").unwrap_err().status, 403);

    assert_eq!(
        project_a.configure(true).unwrap(),
        CanvasSettings { enabled: true }
    );
    // Project B remains disabled (strict project isolation).
    assert_eq!(
        project_b.settings().unwrap(),
        CanvasSettings { enabled: false }
    );

    // Create chat-scoped scene and verify ETag + 304 match.
    let created = project_a.create_chat_scene("chat_1").unwrap();
    assert_eq!(created["name"], "chat-chat_1");
    assert_eq!(created["revision"], 0);

    let fetched = project_a.get_scene("chat_1").unwrap();
    assert_eq!(fetched.scene["name"], "chat-chat_1");
    assert!(fetched.etag_matches(Some(&fetched.etag)));
    assert!(!fetched.etag_matches(Some("\"stale\"")));

    // Save from browser increments revision, strips non-portable appState, updates arrow bindings.
    let saved = project_a
        .save_browser_scene("chat_1", sample_scene("chat-chat_1", 0))
        .unwrap();
    assert_eq!(saved["revision"], 1);
    assert!(saved["appState"].get("collaborators").is_none());
    assert!(saved["appState"].get("selectedElementIds").is_none());
    assert_eq!(saved["appState"]["viewBackgroundColor"], "#ffffff");
    assert_eq!(
        saved["elements"][1]["customData"]["codeberg"]["from"],
        "box-1"
    );
    assert_eq!(
        saved["elements"][1]["customData"]["codeberg"]["to"],
        "box-2"
    );

    // Stale revision yields 409 Conflict.
    let conflict = project_a
        .save_browser_scene("chat_1", sample_scene("chat-chat_1", 0))
        .unwrap_err();
    assert_eq!(conflict.status, 409);
    assert!(conflict.message.contains("revision conflict"));

    // Cross-chat scene name mismatch yields 409 Conflict.
    let wrong_chat = project_a
        .save_browser_scene("chat_1", sample_scene("chat-other", 1))
        .unwrap_err();
    assert_eq!(wrong_chat.status, 409);

    // Path traversal chat ID rejected with 400.
    let traversal = project_a.get_scene("../escape").unwrap_err();
    assert_eq!(traversal.status, 400);
}

#[test]
fn themes_read_preferences_saved_customs_and_separate_generation_worker() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();

    // Missing file returns default theme and worker boundary metadata.
    let initial = read_theme_state(home).unwrap();
    assert_eq!(initial.active_theme_id, "graphite");
    assert!(initial.custom_themes.is_empty());
    assert_eq!(initial.generate_path, THEME_GENERATE_PATH);
    assert_eq!(initial.generation_target, ThemeRouteTarget::OnDemandWorker);

    // Legacy renamed theme ("light" -> "porcelain") and corrupt custom entries handled cleanly.
    write_file(
        &home.join("themes.json"),
        &json!({
            "activeThemeId": "light",
            "customThemes": [
                {
                    "id": "custom-1234",
                    "label": "Midnight Mint",
                    "colorScheme": "dark",
                    "palette": { "background": "#081214", "foreground": "#e6fff8" }
                },
                {
                    "id": "not-custom",
                    "label": "Skipped Invalid"
                }
            ]
        })
        .to_string(),
    );

    let state = read_theme_state(home).unwrap();
    assert_eq!(state.active_theme_id, "porcelain");
    assert_eq!(state.custom_themes.len(), 1);
    assert_eq!(state.custom_themes[0].id, "custom-1234");

    // Atomic save persists active custom theme cleanly.
    let mut updated = state;
    updated.active_theme_id = "custom-1234".into();
    save_theme_state(home, &updated).unwrap();

    let reloaded = read_theme_state(home).unwrap();
    assert_eq!(reloaded.active_theme_id, "custom-1234");

    // Generation request validation stays isolated for the on-demand worker.
    let gen_req = validate_generate_request(&json!({
        "prompt": "Warm sunrise palette",
        "animated": false,
        "base": { "label": "Old", "palette": { "background": "#000" } }
    }))
    .unwrap();
    assert_eq!(gen_req.prompt, "Warm sunrise palette");
    assert!(!gen_req.animated);
    assert!(gen_req.base.is_some());

    let empty_err = validate_generate_request(&json!({ "prompt": "   " })).unwrap_err();
    assert_eq!(empty_err.status, 400);
}

#[test]
fn knowledge_findings_and_learning_review_queues_stay_distinct() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    // Settings: missing defaults to enabled; corrupt pauses learning (enabled=false).
    let defaults = read_learning_settings(root).unwrap();
    assert!(defaults.settings.enabled);
    assert!(!defaults.recovered_from_corrupt);

    write_file(&root.join("settings.json"), r#"{"enabled": "wrong-type"}"#);
    let corrupt = read_learning_settings(root).unwrap();
    assert!(!corrupt.settings.enabled);
    assert!(corrupt.recovered_from_corrupt);

    write_file(
        &root.join("settings.json"),
        r#"{"enabled": true, "codebaseLearnings": true, "futureUnknownKey": 42}"#,
    );
    let loaded = read_learning_settings(root).unwrap();
    assert!(loaded.settings.enabled);
    assert!(loaded.settings.codebase_learnings);
    assert!(!loaded.recovered_from_corrupt);

    // Events log with one solved attempt + feedback (drives sourceRevision for both Knowledge and Learning).
    let events_jsonl = format!(
        "{}\n{}\n",
        json!({
            "type": "attempt_recorded",
            "timestamp": "2027-01-01T10:00:00.000Z",
            "attempt": {
                "attempt_id": "att-1",
                "interaction_id": "int-1",
                "conversation_id": "chat-1",
                "assistant_message_id": "msg-1",
                "user_query": "How does auth token refresh work?",
                "answer": "Auth refreshes via AuthService using sk-ant-secretvalue123456.",
                "evidence_used": [
                    { "repo": "core", "path": "src/auth.rs", "symbol": "refresh", "snippet": "fn refresh() {}" }
                ],
                "retrieved_results": [
                    { "repo": "core", "path": "src/auth.rs", "symbol": "refresh", "snippet": "fn refresh() {}" },
                    { "repo": "core", "path": "src/noise.rs", "symbol": "noop", "snippet": "fn noop() {}" }
                ]
            }
        }),
        json!({
            "type": "feedback_recorded",
            "timestamp": "2027-01-01T10:05:00.000Z",
            "feedback": {
                "feedback_id": "fb-1",
                "attempt_id": "att-1",
                "rating": 3,
                "label": "solved",
                "timestamp": "2027-01-01T10:05:00.000Z"
            }
        })
    );
    write_file(&root.join("events/2027-01-01.jsonl"), &events_jsonl);

    // Compute exact expected source revision SHA-256 of {"attempts":["att-1"],"feedback":["fb-1"]}.
    let expected_rev = {
        use sha2::{Digest, Sha256};
        format!(
            "{:x}",
            Sha256::digest(r#"{"attempts":["att-1"],"feedback":["fb-1"]}"#.as_bytes())
        )
    };

    // 1) Knowledge artifact (codebase finding).
    let artifact_meta = json!({
        "id": "know-1",
        "category": "services",
        "title": "AuthService refresh flow",
        "status": "active",
        "confidence": 0.92,
        "source_interactions": ["int-1"],
        "source_revision": expected_rev,
        "source_commits": [],
        "updated_at": "2027-01-01T10:10:00.000Z",
        "user_confirmed_notes": [
            { "text": "Provisional user note", "confirmed_at": "2027-01-01T10:11:00.000Z" }
        ]
    });
    write_file(
        &root.join("knowledge/services/know-1.md"),
        &format!(
            "---\n{}\n---\n\nAuthService rotates refresh tokens.\n\n## User-confirmed notes (not source-verified)\n- Provisional user note (user-confirmed, 2027-01-01T10:11:00.000Z)\n",
            serde_json::to_string_pretty(&artifact_meta).unwrap()
        ),
    );

    // Codebase study status (settling 'studying' with notes to 'ready' and redacting errors).
    write_file(
        &root.join("codebase-learnings.json"),
        &json!({
            "status": "studying",
            "updated_at": "2027-01-01T10:00:00.000Z",
            "notes": "Core backend notes",
            "error": "Bearer topsecrettoken123"
        })
        .to_string(),
    );

    // Dreaming consolidation report + applied receipt.
    write_file(
        &root.join("dreaming/dream-001.json"),
        &json!({
            "id": "dream-001",
            "created_at": "2027-01-01T11:00:00.000Z",
            "status": "proposed",
            "decisions": [],
            "changes": [
                {
                    "before": { "id": "know-1", "title": "AuthService refresh flow", "status": "active" },
                    "after": { "id": "know-1", "title": "AuthService refresh", "status": "active" },
                    "reason": "Tighten title"
                }
            ]
        })
        .to_string(),
    );
    write_file(
        &root.join("dreaming/dream-001/00000001.json"),
        &json!({
            "status": "applied",
            "decisions": [{ "action": "apply", "timestamp": "2027-01-01T11:05:00.000Z" }]
        })
        .to_string(),
    );

    // 2) Learning dataset candidates & approved training split.
    let cand_ready_id = "example-0123456789abcdef01234567";
    let cand_trained_id = "example-fedcba9876543210fedcba98";
    let cand_stale_id = "example-aaaaaaaaaaaaaaaaaaaaaaaa";

    let cand_ready = json!({
        "id": cand_ready_id,
        "kind": "retrieval",
        "query": "How does auth token refresh work?",
        "extracted_at": "2027-01-01T10:20:00.000Z",
        "extraction_version": 2,
        "source_interaction_id": "int-1",
        "source_revision": expected_rev,
        "feedback": [{ "label": "solved", "reason": "clear" }],
        "repositories": [{ "name": "core" }],
        "payload": {
            "answer": "Auth refreshes via AuthService.",
            "positive": [{ "path": "src/auth.rs" }],
            "hard_negatives": [{ "path": "src/noise.rs" }]
        }
    });
    let cand_trained = json!({
        "id": cand_trained_id,
        "kind": "sft",
        "query": "How does auth token refresh work?",
        "extracted_at": "2027-01-01T10:25:00.000Z",
        "extraction_version": 2,
        "source_interaction_id": "int-1",
        "source_revision": expected_rev,
        "feedback": [{ "label": "solved" }],
        "repositories": [{ "name": "core" }],
        "payload": { "answer": "Auth refreshes via AuthService." }
    });
    let cand_stale = json!({
        "id": cand_stale_id,
        "kind": "sft",
        "query": "Old query",
        "extracted_at": "2027-01-01T09:00:00.000Z",
        "extraction_version": 1,
        "source_interaction_id": "int-1",
        "source_revision": expected_rev,
        "feedback": [],
        "repositories": [],
        "payload": { "answer": "Stale" }
    });

    write_file(
        &root.join(format!("datasets/candidates/{cand_ready_id}.json")),
        &cand_ready.to_string(),
    );
    write_file(
        &root.join(format!("datasets/candidates/{cand_trained_id}.json")),
        &cand_trained.to_string(),
    );
    write_file(
        &root.join(format!("datasets/candidates/{cand_stale_id}.json")),
        &cand_stale.to_string(),
    );
    write_file(
        &root.join(format!("datasets/training/{cand_trained_id}.json")),
        &cand_trained.to_string(),
    );

    // Queue job & evaluation report (with self_graded detection).
    write_file(
        &root.join("jobs/pending/job-eval-1.json"),
        &json!({
            "job_id": "job-eval-1",
            "type": "evaluate_output",
            "interaction_id": "int-1",
            "status": "pending",
            "created_at": "2027-01-01T12:00:00.000Z",
            "updated_at": "2027-01-01T12:00:00.000Z",
            "last_error": "api_key=supersecret999"
        })
        .to_string(),
    );
    let eval_id = "evaluation-0123456789abcdef01234567";
    write_file(
        &root.join(format!("evaluations/reports/{eval_id}.json")),
        &json!({
            "id": eval_id,
            "updated_at": "2027-01-01T12:10:00.000Z",
            "configuration": {
                "candidate": { "model": "anthropic:claude-sonnet-4" },
                "judge": { "model": "anthropic:claude-sonnet-4" }
            }
        })
        .to_string(),
    );

    // Verify Knowledge findings view (strips provisional notes in fresh verified findings).
    let findings = read_knowledge_findings(root).unwrap();
    assert_eq!(findings.all.len(), 1);
    assert_eq!(findings.fresh.len(), 1);
    assert_eq!(
        findings.fresh[0].body,
        "AuthService rotates refresh tokens."
    );
    assert!(findings.fresh[0].user_confirmed_notes.is_none());

    let codebase = read_codebase_study_status(root, true).unwrap();
    assert_eq!(codebase["status"], "ready");
    assert_eq!(codebase["active"], true);
    assert_eq!(codebase["error"], "Bearer [REDACTED]");

    let dreaming = read_dreaming_dashboard(root).unwrap();
    assert_eq!(dreaming["reports"][0]["status"], "applied");
    assert_eq!(dreaming["canGenerate"], true);

    // Verify Learning review queue view (completely distinct from Knowledge findings).
    let review = read_review_dashboard(root).unwrap();
    assert_eq!(review.stats.total, 3);
    assert_eq!(review.stats.ready, 1);
    assert_eq!(review.stats.training, 1);
    assert_eq!(review.stats.stale, 1);
    assert_eq!(review.stats.by_kind.get("retrieval"), Some(&1));

    let single = read_review_candidate(root, cand_ready_id).unwrap().unwrap();
    assert_eq!(single["id"], cand_ready_id);
    assert_eq!(
        read_review_candidate(root, "bad-id").unwrap_err().status,
        400
    );

    // Verify queue status & feedback.
    let status = read_learning_status(root, None).unwrap();
    assert_eq!(status["pending"], 1);
    assert_eq!(status["active"], 1);
    assert_eq!(status["working"], false);

    let single_job = read_learning_status(root, Some("job-eval-1")).unwrap();
    assert_eq!(single_job["last_error"], "api_key=[REDACTED]");

    let feedback = read_conversation_feedback(root, "chat-1", Some("msg-1")).unwrap();
    assert_eq!(feedback["label"], "solved");

    // Verify evaluations (self_graded + secret redaction on jobs).
    let evals = read_evaluations_dashboard(root).unwrap();
    assert_eq!(evals["reports"][0]["self_graded"], true);
    assert_eq!(evals["jobs"][0]["last_error"], "api_key=[REDACTED]");

    let eval_one = read_evaluation_report(root, eval_id).unwrap().unwrap();
    assert_eq!(eval_one["self_graded"], true);

    // Verify exports: openai-chat redacts secrets; knowledge exports verified knowledge artifacts.
    let chat_export = export_dataset(root, "openai-chat").unwrap();
    assert_eq!(chat_export.len(), 1);
    assert!(chat_export[0]["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("[REDACTED]"));

    let knowledge_jsonl = export_dataset_jsonl(root, "knowledge").unwrap();
    assert!(knowledge_jsonl.contains("\"record_type\":\"knowledge_artifact\""));
    assert!(knowledge_jsonl.ends_with('\n'));
}

#[test]
fn meta_and_usage_endpoints_match_contract() {
    let dir = TempDir::new().unwrap();
    let home = dir.path().join("home");
    let learning_root = dir.path().join("learning");
    let usage_dir = dir.path().join("usage");

    // Without configured models (setup state): falls back to fallback_title, learning false by default when no learning root.
    let unconfigured = resolve_meta(&MetaRequest {
        fallback_title: "Codeberg".into(),
        codeberg_home: home.clone(),
        learning_root: None,
        catalog: None,
    })
    .unwrap();
    assert_eq!(unconfigured.title, "Codeberg");
    assert!(!unconfigured.capabilities.learning);

    // With configured model catalog + custom alias choice + learning settings.
    write_file(
        &home.join("model-settings.json"),
        r#"{"chat":{"key":"openai:fast-alias","effort":"low"}}"#,
    );
    write_file(
        &learning_root.join("settings.json"),
        r#"{"enabled":true,"history":true,"historyCapture":true}"#,
    );

    let configured = resolve_meta(&MetaRequest {
        fallback_title: "Codeberg".into(),
        codeberg_home: home.clone(),
        learning_root: Some(learning_root.clone()),
        catalog: Some(&sample_catalog()),
    })
    .unwrap();
    assert_eq!(
        configured.title,
        "Default: gpt-5-mini · reasoning: low · fast-alias"
    );
    assert!(configured.capabilities.learning);
    assert_eq!(
        format_web_title("anthropic:claude-sonnet-4", Some("high")),
        "claude-sonnet-4 · reasoning: high"
    );

    // Usage report reusing crate::usage + CSV export with formula escaping.
    let ts_jan_2 = 1_798_848_000_000_i64; // 2027-01-02T00:00:00Z
    write_file(
        &usage_dir.join("2027-01.jsonl"),
        &format!(
            "{}\n{}\n",
            json!({
                "timestamp": ts_jan_2,
                "project": "p-1",
                "projectName": "=FormulaProj",
                "kind": "chat",
                "model": "anthropic:claude-sonnet-4",
                "key": "anthropic:claude-sonnet-4",
                "inputTokens": 1000,
                "outputTokens": 250,
                "cacheReadTokens": 100,
                "cacheWriteTokens": 50,
                "costUsd": 0.015
            }),
            json!({
                "timestamp": ts_jan_2 + 60_000,
                "project": "p-1",
                "projectName": "NormalProj",
                "kind": "learning",
                "model": "openai:gpt-5-mini",
                "key": "openai:gpt-5-mini",
                "inputTokens": 500,
                "outputTokens": 100,
                "cacheReadTokens": null,
                "cacheWriteTokens": 0,
                "costUsd": null
            })
        ),
    );

    let report = resolve_usage_report(
        &usage_dir,
        &UsageQuery {
            start: Some("2027-01-01".into()),
            end: Some("2027-01-10".into()),
            kind: Some("all".into()),
            page: Some(1),
        },
        0,
    )
    .unwrap();
    assert_eq!(report["totals"]["requests"], 2);
    assert_eq!(report["totals"]["inputTokens"], 1500);
    assert_eq!(report["totals"]["unpricedRequests"], 1);
    assert_eq!(report["failedWrites"], 0);
    assert_eq!(report["pageSize"], 25);

    let csv = resolve_usage_csv(
        &usage_dir,
        &UsageQuery {
            start: Some("2027-01-01".into()),
            end: Some("2027-01-10".into()),
            kind: Some("chat".into()),
            page: Some(1),
        },
    )
    .unwrap();
    assert!(csv.starts_with("Date (UTC),Project,Type,Model,Model key,"));
    assert!(csv.contains("\"'=FormulaProj\""));
    assert!(!csv.contains("NormalProj"));

    // Invalid usage window rejected with 400.
    let bad_window = resolve_usage_report(
        &usage_dir,
        &UsageQuery {
            start: Some("2027-01-10".into()),
            end: Some("2027-01-01".into()),
            kind: None,
            page: None,
        },
        0,
    )
    .unwrap_err();
    assert_eq!(bad_window.status, 400);
}

#[test]
fn symlinks_and_path_traversal_are_rejected_across_services() {
    let dir = TempDir::new().unwrap();
    let secret = dir.path().join("outside-secret.json");
    write_file(&secret, r#"{"enabled": true, "secret": "do-not-read"}"#);

    // Bounded reader rejects symlinked files.
    let link = dir.path().join("link.json");
    symlink(&secret, &link).unwrap();
    assert!(read_bounded_file(&link, DEFAULT_JSON_LIMIT).is_err());

    // Canvas rejects symlinked settings.json and symlinked scene files.
    let canvas_root = dir.path().join("canvas");
    fs::create_dir_all(&canvas_root).unwrap();
    symlink(&secret, canvas_root.join("settings.json")).unwrap();
    let canvas = CanvasService::new(canvas_root.clone(), false);
    assert_eq!(canvas.settings().unwrap_err().status, 503);

    fs::remove_file(canvas_root.join("settings.json")).unwrap();
    canvas.configure(true).unwrap();
    symlink(&secret, canvas_root.join("chat-chat_sym.excalidraw")).unwrap();
    assert_eq!(canvas.get_scene("chat_sym").unwrap_err().status, 503);

    // Themes rejects symlinked themes.json.
    let theme_home = dir.path().join("theme-home");
    fs::create_dir_all(&theme_home).unwrap();
    symlink(&secret, theme_home.join("themes.json")).unwrap();
    assert!(read_theme_state(&theme_home).is_err());

    // Extensions skips symlinked skill directories and warns on symlinked mcp.json.
    let ext_home = dir.path().join("ext-home");
    let ext_proj = dir.path().join("ext-proj");
    let evil_skill_dir = dir.path().join("evil-skills");
    write_file(
        &evil_skill_dir.join("evil/SKILL.md"),
        "---\nname: evil\ndescription: escaped\n---\n",
    );
    fs::create_dir_all(ext_home.join("skills")).unwrap();
    symlink(&evil_skill_dir, ext_home.join("skills/linked")).unwrap();
    fs::create_dir_all(&ext_proj).unwrap();
    symlink(&secret, ext_proj.join("mcp.json")).unwrap();

    let ext = list_extensions(
        &ExtensionsQuery {
            user_home: dir.path().join("empty-user"),
            codeberg_home: ext_home,
            project_home: Some(ext_proj),
            indexed_roots: vec![],
            cwd: dir.path().to_path_buf(),
            env: BTreeMap::new(),
        },
        None,
    )
    .unwrap();
    assert!(ext.skills.is_empty());
    assert!(!ext.warnings.is_empty());

    // Learning status rejects path traversal in job_id.
    let learning_root = dir.path().join("learning-sec");
    fs::create_dir_all(&learning_root).unwrap();
    let bad_job = read_learning_status(&learning_root, Some("../outside-secret")).unwrap_err();
    assert_eq!(bad_job.status, 400);

    // Bounded reader rejects files exceeding max_bytes.
    let oversized = dir.path().join("oversized.json");
    write_file(&oversized, &"x".repeat(128));
    assert!(read_bounded_file(&oversized, 64).is_err());
}

#[test]
fn export_dedup_unreadable_dreaming_receipt_and_multipage_usage_csv() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("learning");

    // Two attempts for the same prompt (one rejected, one solved) -> preference export,
    // plus a held-out eval with the same query family -> blocks training export leakage.
    let events = format!(
        "{}\n{}\n{}\n{}\n",
        json!({
            "type": "attempt_recorded",
            "timestamp": "2027-01-01T10:00:00.000Z",
            "attempt": {
                "attempt_id": "att-bad",
                "interaction_id": "int-pref",
                "conversation_id": "chat-p",
                "assistant_message_id": "m1",
                "user_query": "How does cache eviction work?",
                "answer": "Wrong answer",
                "evidence_used": [],
                "retrieved_results": []
            }
        }),
        json!({
            "type": "attempt_recorded",
            "timestamp": "2027-01-01T10:01:00.000Z",
            "attempt": {
                "attempt_id": "att-good",
                "interaction_id": "int-pref",
                "conversation_id": "chat-p",
                "assistant_message_id": "m2",
                "user_query": "How does cache eviction work?",
                "answer": "LRU eviction drops oldest entries.",
                "evidence_used": [
                    { "repo": "core", "path": "src/cache.rs", "symbol": "evict", "snippet": "fn evict() {}" }
                ],
                "retrieved_results": [
                    { "repo": "core", "path": "src/cache.rs", "symbol": "evict", "snippet": "fn evict() {}" },
                    { "repo": "core", "path": "src/other.rs", "symbol": "other", "snippet": "fn other() {}" }
                ]
            }
        }),
        json!({
            "type": "feedback_recorded",
            "timestamp": "2027-01-01T10:02:00.000Z",
            "feedback": {
                "feedback_id": "fb-bad",
                "attempt_id": "att-bad",
                "rating": 1,
                "label": "not_useful",
                "timestamp": "2027-01-01T10:02:00.000Z"
            }
        }),
        json!({
            "type": "feedback_recorded",
            "timestamp": "2027-01-01T10:03:00.000Z",
            "feedback": {
                "feedback_id": "fb-good",
                "attempt_id": "att-good",
                "rating": 3,
                "label": "solved",
                "timestamp": "2027-01-01T10:03:00.000Z"
            }
        })
    );
    write_file(&root.join("events/2027-01-01.jsonl"), &events);

    let rev = {
        use sha2::{Digest, Sha256};
        format!(
            "{:x}",
            Sha256::digest(
                r#"{"attempts":["att-bad","att-good"],"feedback":["fb-bad","fb-good"]}"#.as_bytes()
            )
        )
    };

    write_file(
        &root.join("datasets/training/example-111111111111111111111111.json"),
        &json!({
            "id": "example-111111111111111111111111",
            "kind": "preferences",
            "query": "How does cache eviction work?",
            "extracted_at": "2027-01-01T10:05:00.000Z",
            "extraction_version": 2,
            "source_interaction_id": "int-pref",
            "source_revision": rev,
            "feedback": [],
            "repositories": [],
            "payload": {}
        })
        .to_string(),
    );
    write_file(
        &root.join("datasets/training/example-222222222222222222222222.json"),
        &json!({
            "id": "example-222222222222222222222222",
            "kind": "hard_negatives",
            "query": "How does cache eviction work?",
            "extracted_at": "2027-01-01T10:05:00.000Z",
            "extraction_version": 2,
            "source_interaction_id": "int-pref",
            "source_revision": rev,
            "feedback": [],
            "repositories": [],
            "payload": { "hard_negatives": [{ "path": "src/other.rs" }] }
        })
        .to_string(),
    );

    let prefs = export_dataset(&root, "preference").unwrap();
    assert_eq!(prefs.len(), 1);
    assert_eq!(
        prefs[0]["chosen"][0]["content"],
        "LRU eviction drops oldest entries."
    );

    let retrieval = export_dataset(&root, "query-positive-negative").unwrap();
    assert_eq!(retrieval.len(), 1);
    assert_eq!(retrieval[0]["negative"].as_array().unwrap().len(), 1);

    let embedding = export_dataset(&root, "embedding").unwrap();
    assert_eq!(embedding.len(), 1);
    assert_eq!(
        embedding[0]["hard_negative_chunks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Adding a held-out eval with the same query family excludes it from training exports.
    write_file(
        &root.join("datasets/eval/example-333333333333333333333333.json"),
        &json!({
            "id": "example-333333333333333333333333",
            "kind": "retrieval",
            "query": "How does cache eviction work?",
            "extracted_at": "2027-01-01T10:06:00.000Z",
            "extraction_version": 2,
            "source_interaction_id": "int-other",
            "source_revision": rev,
            "feedback": [],
            "repositories": [],
            "payload": {}
        })
        .to_string(),
    );
    assert!(export_dataset(&root, "preference").unwrap().is_empty());

    // Dreaming unreadable receipt after applied falls back to "undone".
    write_file(
        &root.join("dreaming/dream-corrupt.json"),
        &json!({
            "id": "dream-corrupt",
            "created_at": "2027-01-01T11:00:00.000Z",
            "status": "applied",
            "decisions": [],
            "changes": []
        })
        .to_string(),
    );
    write_file(
        &root.join("dreaming/dream-corrupt/00000001.json"),
        "{corrupt",
    );
    let dreaming = read_dreaming_dashboard(&root).unwrap();
    assert_eq!(dreaming["reports"][0]["status"], "undone");

    // Multi-page usage CSV (>25 rows) exports every row across pages.
    let usage_dir = dir.path().join("usage");
    let mut ledger = String::new();
    let base_ts = 1_798_848_000_000_i64;
    for i in 0..30_i64 {
        ledger.push_str(
            &json!({
                "timestamp": base_ts + i * 1000,
                "project": "p-1",
                "projectName": "MultiPage",
                "kind": "chat",
                "model": "openai:gpt-5-mini",
                "key": "openai:gpt-5-mini",
                "inputTokens": 10,
                "outputTokens": 5,
                "cacheReadTokens": 0,
                "cacheWriteTokens": 0,
                "costUsd": 0.001
            })
            .to_string(),
        );
        ledger.push('\n');
    }
    write_file(&usage_dir.join("2027-01.jsonl"), &ledger);

    let csv = resolve_usage_csv(
        &usage_dir,
        &UsageQuery {
            start: Some("2027-01-01".into()),
            end: Some("2027-01-10".into()),
            kind: Some("chat".into()),
            page: Some(1),
        },
    )
    .unwrap();
    // 1 header + 30 data lines + trailing empty after final CRLF.
    assert_eq!(csv.split("\r\n").count(), 32);
}

#[test]
fn canonical_knowledge_artifact_roundtrips_via_local_views() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();

    let meta = json!({
        "id": "know-canonical",
        "category": "flows",
        "title": "Token refresh pipeline",
        "status": "active",
        "confidence": "high",
        "source_interactions": ["int-9"],
        "source_commits": { "repo": "abc123def456" },
        "updated_at": "2027-01-01T12:00:00.000Z"
    });
    write_file(
        &root.join("knowledge/flows/token-refresh.md"),
        &format!(
            "---\n{}\n---\n\nRefreshes tokens atomically.\n",
            serde_json::to_string_pretty(&meta).unwrap()
        ),
    );

    let findings = read_knowledge_findings(root).unwrap();
    assert_eq!(findings.all.len(), 1);
    assert_eq!(findings.all[0].confidence, json!("high"));
    assert_eq!(
        findings.all[0].source_commits,
        json!({ "repo": "abc123def456" })
    );
}

#[test]
fn dreaming_projection_heading_note_strip_and_status_filters_in_local_views() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();

    let events_jsonl = format!(
        "{}\n{}\n",
        json!({
            "type": "attempt_recorded",
            "attempt": { "attempt_id": "att-9", "interaction_id": "int-9" }
        }),
        json!({
            "type": "feedback_recorded",
            "feedback": { "feedback_id": "fb-9", "attempt_id": "att-9" }
        })
    );
    write_file(&root.join("events/2027-01-01.jsonl"), &events_jsonl);

    let expected_rev = {
        use sha2::{Digest, Sha256};
        format!(
            "{:x}",
            Sha256::digest(r#"{"attempts":["att-9"],"feedback":["fb-9"]}"#.as_bytes())
        )
    };

    let base_keep = json!({
        "id": "know-keep-lv",
        "title": "Old title",
        "category": "services",
        "slug": "keep-lv",
        "created_at": "2027-01-01T10:00:00Z",
        "updated_at": "2027-01-01T10:00:00Z",
        "last_verified_at": "2027-01-01T10:00:00Z",
        "repositories": [],
        "source_interactions": ["int-9"],
        "source_revision": expected_rev,
        "source_commits": {},
        "confidence": "high",
        "status": "active"
    });
    let body_with_heading_only =
        "Verified body.\n\n## User-confirmed notes (not source-verified)\n- Orphan note";
    write_file(
        &root.join("knowledge/services/keep-lv.md"),
        &format!(
            "---\n{}\n---\n\n{body_with_heading_only}\n",
            serde_json::to_string_pretty(&base_keep).unwrap()
        ),
    );

    let mut before = base_keep.clone();
    before["body"] = json!(body_with_heading_only);
    let mut after = before.clone();
    after["title"] = json!("Projected Dream Title");

    write_file(
        &root.join("dreaming/dream-lv-1.json"),
        &json!({
            "schema_version": 1,
            "id": "dream-lv-1",
            "created_at": "2027-01-01T11:00:00Z",
            "summary": "Rename",
            "considered": 1,
            "omitted": 0,
            "status": "proposed",
            "decisions": [],
            "changes": [{ "before": before, "after": after, "reason": "Clearer" }]
        })
        .to_string(),
    );
    write_file(
        &root.join("dreaming/dream-lv-1/00000001.json"),
        &json!({
            "status": "applied",
            "decisions": [{ "action": "apply", "timestamp": "2027-01-01T11:05:00Z" }]
        })
        .to_string(),
    );

    let findings = read_knowledge_findings(root).unwrap();
    assert_eq!(findings.fresh.len(), 1);
    assert_eq!(findings.fresh[0].title, "Projected Dream Title");
    assert_eq!(findings.fresh[0].body, "Verified body.");

    let exported = export_dataset(root, "knowledge").unwrap();
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0]["title"], "Projected Dream Title");
    assert_eq!(exported[0]["body"], "Verified body.");

    // Status filters out disabled & future-backoff jobs from integer active count.
    write_file(
        &root.join("settings.json"),
        &json!({ "enabled": true, "knowledge": false, "datasets": true }).to_string(),
    );
    write_file(
        &root.join("jobs/pending/job-disabled.json"),
        &json!({
            "job_id": "job-disabled",
            "type": "extract_knowledge",
            "interaction_id": "int-9",
            "status": "pending",
            "created_at": "2027-01-01T10:00:00Z",
            "updated_at": "2027-01-01T10:00:00Z"
        })
        .to_string(),
    );
    write_file(
        &root.join("jobs/pending/job-future.json"),
        &json!({
            "job_id": "job-future",
            "type": "extract_dataset",
            "interaction_id": "int-9",
            "status": "pending",
            "created_at": "2027-01-01T10:00:00Z",
            "updated_at": "2027-01-01T10:00:00Z",
            "next_attempt_at": "2099-01-01T00:00:00Z"
        })
        .to_string(),
    );
    write_file(
        &root.join("jobs/processing/job-running.json"),
        &json!({
            "job_id": "job-running",
            "type": "extract_dataset",
            "interaction_id": "int-9",
            "status": "processing",
            "created_at": "2027-01-01T10:00:00Z",
            "updated_at": "2027-01-01T10:00:00Z",
            "last_error": "Bearer topsecrettoken"
        })
        .to_string(),
    );

    let status = read_learning_status(root, None).unwrap();
    assert_eq!(status["pending"], 2);
    assert_eq!(status["processing"], 1);
    assert_eq!(status["active"], 1);
    assert_eq!(status["working"], true);

    let job_view = read_learning_status(root, Some("job-running")).unwrap();
    assert_eq!(job_view["last_error"], "Bearer [REDACTED]");
}
