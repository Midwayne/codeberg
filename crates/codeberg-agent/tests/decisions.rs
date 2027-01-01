//! Integration tests for `codeberg_agent::decisions`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::decisions::{
    decision_tools, normalize_distribution, validate_answer, validate_files,
    validate_value_against_schema, AskDecisionModelTool, CacheScopePolicy, DecisionAnswer,
    DecisionCache, DecisionCatalog, DecisionChoice, DecisionFile, DecisionQuestion,
    DecisionQuestionType, DecisionRouter, DecisionToolInput, DecisionUsageRecord,
    DecisionUsageSink, LocalRootFileReader, MemoryUsageSink, ToolFileReader,
    ASK_DECISION_MODEL_TOOL,
};
use codeberg_agent::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};
use codeberg_llm::{
    ContentBlock, FinishReason, LlmError, LlmProvider, ModelEventStream, ModelPricing,
    ModelRegistry, ModelRequest, ModelResponse, TokenUsage,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

const SAMPLE_MODELS_YAML: &str = r#"
providers:
  openai:
    base_url: https://api.openai.com/v1
    api_key_env: OPENAI_API_KEY
    headers:
      X-Test: ok
    models:
      fast:
        model: gpt-5-mini
        label: Fast
        context_window: 128000
        efforts: [low, medium]
        inputs: [text]
        pricing:
          input: 1.0
          output: 2.0
    decision_models:
      judge:
        model: gpt-5-mini
        label: Judge
      backup:
        model: gpt-5-backup
        label: Backup
  typesafe:
    decision_models:
      nano:
        model: ts-nano
        label: Nano
decisions: openai:judge
"#;

struct MockDecisionProvider {
    calls: AtomicUsize,
    responses: Mutex<Vec<Result<ModelResponse, LlmError>>>,
    seen: Mutex<Vec<ModelRequest>>,
}

impl MockDecisionProvider {
    fn new(responses: Vec<Result<ModelResponse, LlmError>>) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            responses: Mutex::new(responses),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn seen_requests(&self) -> Vec<ModelRequest> {
        self.seen.lock().expect("seen poisoned").clone()
    }
}

#[async_trait]
impl LlmProvider for MockDecisionProvider {
    async fn stream(
        &self,
        _req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        Err(LlmError::Provider {
            code: None,
            message: "unused in mock".into(),
        })
    }

    async fn generate(
        &self,
        req: ModelRequest,
        _cancel: CancellationToken,
    ) -> Result<ModelResponse, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().expect("seen poisoned").push(req);
        let mut queue = self.responses.lock().expect("responses poisoned");

        if queue.len() == 1 {
            return queue[0].clone_for_test();
        }

        queue.remove(0)
    }
}

trait CloneResp {
    fn clone_for_test(&self) -> Result<ModelResponse, LlmError>;
}

impl CloneResp for Result<ModelResponse, LlmError> {
    fn clone_for_test(&self) -> Result<ModelResponse, LlmError> {
        match self {
            Ok(resp) => Ok(resp.clone()),
            Err(err) => Err(LlmError::Provider {
                code: None,
                message: err.to_string(),
            }),
        }
    }
}

struct FailingUsageSink;

#[async_trait]
impl DecisionUsageSink for FailingUsageSink {
    async fn record(&self, _record: DecisionUsageRecord) -> Result<(), String> {
        Err("disk full".to_owned())
    }
}

struct FakeReadFileTool {
    content: String,
}

#[async_trait]
impl ToolExecutor for FakeReadFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read_file".to_owned(),
            description: "fake read_file".to_owned(),
            input_schema: json!({ "type": "object" }),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let start = args["start_line"].as_u64().unwrap_or(1);
        let end = args["end_line"].as_u64().unwrap_or(2);
        ToolOutcome::ok(json!({
            "content": self.content,
            "start_line": start,
            "end_line": end,
            "total_lines": 50,
        }))
    }
}

fn json_response(
    value: Value,
    input_tokens: u64,
    output_tokens: u64,
) -> Result<ModelResponse, LlmError> {
    Ok(ModelResponse {
        content: vec![ContentBlock::Text {
            text: serde_json::to_string(&value).expect("serialize"),
        }],
        finish_reason: FinishReason::Stop,
        usage: Some(TokenUsage {
            input_tokens,
            output_tokens,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            reasoning_tokens: 0,
        }),
    })
}

fn sample_registry() -> ModelRegistry {
    ModelRegistry::from_yaml(SAMPLE_MODELS_YAML, Path::new(".")).expect("parse models.yml")
}

fn predicate_q(name: &str) -> DecisionQuestion {
    DecisionQuestion {
        name: name.to_owned(),
        kind: DecisionQuestionType::Predicate,
        instructions: "Is this relevant?".to_owned(),
        choices: None,
        levels: None,
    }
}

#[test]
fn catalog_resolves_available_models_default_and_target_metadata() {
    let registry = sample_registry();

    let filtered = DecisionCatalog::from_registry(&registry, |env| env == "OPENAI_API_KEY");
    assert_eq!(filtered.models().len(), 2);
    assert_eq!(filtered.default_key(), Some("openai:judge"));

    let resolved = filtered.resolve(None).expect("default model");
    assert_eq!(resolved.key, "openai:judge");

    let target = filtered.to_model_target(resolved);
    assert_eq!(target.provider, "openai");
    assert_eq!(target.model, "gpt-5-mini");
    assert_eq!(
        target.base_url.as_deref(),
        Some("https://api.openai.com/v1/")
    );
    assert_eq!(target.headers.get("X-Test").map(String::as_str), Some("ok"));
    assert_eq!(target.api_key_env.as_deref(), Some("OPENAI_API_KEY"));

    assert_eq!(
        filtered.resolve(Some("typesafe:nano")).unwrap_err().code(),
        "decision_model_not_found"
    );

    let unavailable = DecisionCatalog::from_registry(&registry, |env| env == "TYPESAFE_API_KEY");
    assert_eq!(unavailable.default_key(), None);
    assert_eq!(
        unavailable.resolve(None).unwrap_err().code(),
        "decision_model_unavailable"
    );
    assert_eq!(
        unavailable.resolve(Some("typesafe:nano")).unwrap().key,
        "typesafe:nano"
    );
}

#[test]
fn schema_validation_accepts_valid_inputs_and_rejects_bad_shapes() {
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["answers"],
        "properties": {
            "answers": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "required": ["name", "type"],
                    "properties": {
                        "name": { "type": "string", "minLength": 1 },
                        "type": { "type": "string", "enum": ["predicate", "refusal"] }
                    }
                }
            }
        }
    });

    assert!(validate_value_against_schema(
        &json!({ "answers": [{ "name": "q1", "type": "predicate" }] }),
        &schema
    )
    .is_ok());
    assert_eq!(
        validate_value_against_schema(&json!({ "answers": [], "extra": 1 }), &schema)
            .unwrap_err()
            .code(),
        "decision_schema_invalid"
    );
    assert_eq!(
        validate_value_against_schema(
            &json!({ "answers": [{ "name": "q1", "type": "bad" }] }),
            &schema
        )
        .unwrap_err()
        .code(),
        "decision_schema_invalid"
    );
}

#[test]
fn distribution_normalization_handles_both_formats_and_rejects_invalid_sets() {
    let choice_q = DecisionQuestion {
        name: "next_file".to_owned(),
        kind: DecisionQuestionType::Choice,
        instructions: "Pick a file".to_owned(),
        choices: Some(vec![
            DecisionChoice {
                value: "cache.rs".to_owned(),
                description: None,
            },
            DecisionChoice {
                value: "routes.rs".to_owned(),
                description: None,
            },
        ]),
        levels: None,
    };

    let openai_dist = validate_answer(
        &choice_q,
        &json!({
            "type": "choice",
            "choice": "cache.rs",
            "confidence": 0.7,
            "probabilities": [
                { "value": "routes.rs", "probability": 0.3 },
                { "value": "cache.rs", "probability": 0.7 }
            ]
        }),
    )
    .expect("openai answer");

    let system_one_dist = validate_answer(
        &choice_q,
        &json!({
            "type": "choice",
            "choice": "cache.rs",
            "confidence": 0.7,
            "probabilities": { "cache.rs": 0.7, "routes.rs": 0.3 }
        }),
    )
    .expect("system-one answer");

    assert_eq!(openai_dist, system_one_dist);

    let score_q = DecisionQuestion {
        name: "priority".to_owned(),
        kind: DecisionQuestionType::Score,
        instructions: "Score relevance".to_owned(),
        choices: None,
        levels: Some(vec!["Unrelated".to_owned(), "Relevant".to_owned()]),
    };

    let score_dist = normalize_distribution(&score_q, Some(&json!({ "0": 0.2, "1": 0.8 })))
        .expect("score dist")
        .expect("some dist");
    assert_eq!(score_dist[0].label.as_deref(), Some("Unrelated"));
    assert_eq!(score_dist[1].probability, 0.8);

    for bad in [
        json!({ "cache.rs": 0.8 }),
        json!({ "cache.rs": 0.8, "invented.rs": 0.2 }),
        json!({ "cache.rs": 0.8, "routes.rs": 0.8 }),
        json!({ "cache.rs": -0.1, "routes.rs": 1.1 }),
    ] {
        assert_eq!(
            normalize_distribution(&choice_q, Some(&bad))
                .unwrap_err()
                .code(),
            "invalid_decision_distribution"
        );
    }
}

#[tokio::test]
async fn cache_hits_avoid_duplicate_provider_calls_and_key_on_model_prompt_schema_and_files() {
    let registry = sample_registry();
    let catalog = DecisionCatalog::from_registry_all(&registry);
    let provider = Arc::new(MockDecisionProvider::new(vec![json_response(
        json!({
            "answers": [
                { "name": "file_1", "type": "predicate", "probability": 0.9, "confidence": 0.8 }
            ]
        }),
        100,
        20,
    )]));

    let usage_sink = Arc::new(MemoryUsageSink::new());
    let dir = tempfile::tempdir().expect("tempdir");
    let file_path = dir.path().join("src.rs");
    std::fs::write(&file_path, "fn main() {\n    println!(\"v1\");\n}\n").expect("write");

    let mut roots = BTreeMap::new();
    roots.insert("repo".to_owned(), dir.path().to_path_buf());
    let reader = Arc::new(LocalRootFileReader::new(roots));

    let router = Arc::new(
        DecisionRouter::new(catalog, provider.clone())
            .with_env_lookup(|_| None)
            .with_file_reader(reader)
            .with_usage_sink(usage_sink.clone()),
    );

    let tools = decision_tools(Arc::clone(&router));
    assert_eq!(tools[0].spec().name, ASK_DECISION_MODEL_TOOL);
    let tool = AskDecisionModelTool::new(Arc::clone(&router));

    let mut ctx = ToolCallContext::minimal("dec-1", CancellationToken::new());
    ctx.project_id = Some("proj-1".to_owned());
    ctx.chat_id = Some("chat-1".to_owned());
    ctx.run_id = Some("run-1".to_owned());

    let args = json!({
        "state": "Check entry point",
        "files": [{ "repo": "repo", "path": "src.rs", "start_line": 1, "end_line": 3 }]
    });

    let first = tool.execute(args.clone(), &ctx).await;
    let second = tool.execute(args.clone(), &ctx).await;

    let ToolOutcome::Ok { output: out1, .. } = first else {
        panic!("expected ok first, got {first:?}");
    };
    let ToolOutcome::Ok { output: out2, .. } = second else {
        panic!("expected ok second, got {second:?}");
    };

    assert_eq!(out1["cached"], false);
    assert_eq!(out2["cached"], true);
    assert_eq!(out1["files"][0]["question"], "file_1");
    assert!(!out1.to_string().contains("println!(\"v1\")"));
    assert_eq!(provider.call_count(), 1);

    let records = usage_sink.records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].model_key, "openai:judge");
    assert_eq!(records[0].project_id.as_deref(), Some("proj-1"));
    assert_eq!(records[0].chat_id.as_deref(), Some("chat-1"));
    assert_eq!(records[0].run_id.as_deref(), Some("run-1"));
    assert_eq!(records[0].usage.input_tokens, 100);
    assert!((records[0].estimated_cost_usd.unwrap() - 0.00014).abs() < 1e-9);

    let stats = router.efficiency().snapshot();
    assert_eq!(stats.total_requests, 2);
    assert_eq!(stats.cache_hits, 1);
    assert_eq!(stats.cache_misses, 1);
    assert!((stats.hit_rate - 0.5).abs() < 1e-9);
    assert_eq!(stats.saved_input_tokens, 100);
    assert_eq!(stats.distribution.predicate_count, 2);
    assert!((stats.distribution.mean_probability.unwrap() - 0.9).abs() < 1e-9);

    // Changing the underlying file bytes changes the attachments hash -> cache miss.
    std::fs::write(&file_path, "fn main() {\n    println!(\"v2\");\n}\n").expect("rewrite");
    let after_edit = tool.execute(args.clone(), &ctx).await;
    assert!(matches!(after_edit, ToolOutcome::Ok { output, .. } if output["cached"] == false));
    assert_eq!(provider.call_count(), 2);

    // Changing model key -> cache miss.
    let mut alt_args = args.clone();
    alt_args["model"] = json!("openai:backup");
    let other_model = tool.execute(alt_args, &ctx).await;
    assert!(matches!(other_model, ToolOutcome::Ok { output, .. } if output["cached"] == false));
    assert_eq!(provider.call_count(), 3);

    // Changing response_schema -> cache miss.
    let mut schema_args = args;
    schema_args["response_schema"] = json!({ "type": "object", "required": ["answers"] });
    let with_schema = tool.execute(schema_args, &ctx).await;
    assert!(matches!(with_schema, ToolOutcome::Ok { output, .. } if output["cached"] == false));
    assert_eq!(provider.call_count(), 4);
}

#[tokio::test]
async fn handles_file_validation_tool_reader_symlinks_usage_errors_and_scope_policy() {
    let bad_files = [
        DecisionFile {
            repo: "repo".into(),
            path: "/etc/passwd".into(),
            start_line: None,
            end_line: None,
        },
        DecisionFile {
            repo: "repo".into(),
            path: "../secret.rs".into(),
            start_line: None,
            end_line: None,
        },
        DecisionFile {
            repo: "repo".into(),
            path: "a\\b.rs".into(),
            start_line: None,
            end_line: None,
        },
        DecisionFile {
            repo: "repo".into(),
            path: "a.rs".into(),
            start_line: Some(1),
            end_line: Some(250),
        },
    ];

    for bad in bad_files {
        assert_eq!(
            validate_files(&[bad]).unwrap_err().code(),
            "invalid_decision_file"
        );
    }

    let dup = validate_files(&[
        DecisionFile {
            repo: "repo".into(),
            path: "b.rs".into(),
            start_line: Some(1),
            end_line: Some(10),
        },
        DecisionFile {
            repo: "repo".into(),
            path: "a.rs".into(),
            start_line: Some(1),
            end_line: Some(10),
        },
        DecisionFile {
            repo: "repo".into(),
            path: "a.rs".into(),
            start_line: Some(1),
            end_line: Some(10),
        },
    ])
    .expect("deduped");
    assert_eq!(dup.len(), 2);
    assert_eq!(dup[0].path, "a.rs");

    #[cfg(unix)]
    {
        let root_dir = tempfile::tempdir().expect("root");
        let outside = tempfile::tempdir().expect("outside");
        let secret = outside.path().join("secret.txt");
        std::fs::write(&secret, "top-secret").expect("secret");
        std::os::unix::fs::symlink(&secret, root_dir.path().join("link.txt")).expect("symlink");

        let mut roots = BTreeMap::new();
        roots.insert("repo".to_owned(), root_dir.path().to_path_buf());
        let local_reader = Arc::new(LocalRootFileReader::new(roots));
        let catalog = DecisionCatalog::from_registry_all(&sample_registry());
        let provider = Arc::new(MockDecisionProvider::new(vec![json_response(
            json!({ "answers": [] }),
            1,
            1,
        )]));
        let router = DecisionRouter::new(catalog, provider)
            .with_env_lookup(|_| None)
            .with_file_reader(local_reader);
        let err = router
            .execute(
                DecisionToolInput {
                    state: "inspect".into(),
                    questions: None,
                    files: Some(vec![DecisionFile {
                        repo: "repo".into(),
                        path: "link.txt".into(),
                        start_line: None,
                        end_line: None,
                    }]),
                    model: None,
                    response_schema: None,
                },
                &ToolCallContext::minimal("sym", CancellationToken::new()),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "decision_file_read_failed");
    }

    // ToolFileReader + failing usage sink + RequireRunOrChat policy + custom pricing.
    let catalog = DecisionCatalog::from_registry_all(&sample_registry()).with_pricing(
        "openai:judge",
        ModelPricing {
            input: 2.0,
            output: 4.0,
            cache_read: None,
            cache_write: None,
        },
    );
    let provider = Arc::new(MockDecisionProvider::new(vec![json_response(
        json!({ "answers": [{ "name": "q", "type": "refusal" }] }),
        10,
        5,
    )]));
    let cache = Arc::new(
        DecisionCache::new(Duration::from_secs(60), 8)
            .with_scope_policy(CacheScopePolicy::RequireRunOrChat),
    );
    let router = DecisionRouter::new(catalog, provider.clone())
        .with_env_lookup(|_| None)
        .with_cache(cache)
        .with_file_reader(Arc::new(ToolFileReader::new(Arc::new(FakeReadFileTool {
            content: "fn alpha() {}".to_owned(),
        }))))
        .with_usage_sink(Arc::new(FailingUsageSink));

    let ctx = ToolCallContext::minimal("unscoped", CancellationToken::new());
    let input = DecisionToolInput {
        state: "Check alpha".into(),
        questions: Some(vec![predicate_q("q")]),
        files: Some(vec![DecisionFile {
            repo: "repo".into(),
            path: "alpha.rs".into(),
            start_line: Some(1),
            end_line: Some(2),
        }]),
        model: None,
        response_schema: None,
    };

    let r1 = router.execute(input.clone(), &ctx).await.expect("r1 ok");
    let r2 = router.execute(input, &ctx).await.expect("r2 ok");
    assert!(!r1.cached && !r2.cached);
    assert_eq!(provider.call_count(), 2);
    assert!(matches!(r1.answers[0], DecisionAnswer::Refusal { .. }));
    assert_eq!(router.efficiency().snapshot().distribution.refusal_count, 2);
    assert!(provider.seen_requests()[0].response_format.is_some());
}

#[test]
fn draft07_schema_validation_and_null_probabilities() {
    assert!(validate_value_against_schema(&json!(1), &json!(true)).is_ok());
    assert!(validate_value_against_schema(&json!(1), &json!(false)).is_err());

    let nullable = json!({ "type": ["string", "null"] });
    assert!(validate_value_against_schema(&json!("ok"), &nullable).is_ok());
    assert!(validate_value_against_schema(&json!(null), &nullable).is_ok());
    assert!(validate_value_against_schema(&json!(42), &nullable).is_err());
    assert!(validate_value_against_schema(&json!("x"), &json!({ "type": "bogus" })).is_err());

    let rich_schema = json!({
        "definitions": {
            "tag": { "type": "string", "pattern": "^[a-z]+$" }
        },
        "type": "object",
        "required": ["kind", "score", "tags"],
        "properties": {
            "kind": { "const": "audit" },
            "score": {
                "type": "number",
                "exclusiveMinimum": 0,
                "exclusiveMaximum": 10,
                "multipleOf": 0.5
            },
            "tags": {
                "type": "array",
                "uniqueItems": true,
                "items": { "$ref": "#/definitions/tag" }
            },
            "mode": {
                "oneOf": [
                    { "type": "string", "minLength": 2 },
                    { "type": "integer" }
                ]
            }
        },
        "additionalProperties": { "type": "boolean" },
        "not": { "properties": { "kind": { "const": "banned" } }, "required": ["kind"] },
        "if": { "properties": { "score": { "minimum": 5 } } },
        "then": { "required": ["mode"] },
        "else": { "anyOf": [{ "required": ["tags"] }] }
    });

    assert!(validate_value_against_schema(
        &json!({
            "kind": "audit",
            "score": 5.5,
            "tags": ["fast", "safe"],
            "mode": "strict",
            "extraFlag": true
        }),
        &rich_schema
    )
    .is_ok());

    for bad in [
        json!({ "kind": "wrong", "score": 2.5, "tags": ["a"] }),
        json!({ "kind": "audit", "score": 0, "tags": ["a"] }),
        json!({ "kind": "audit", "score": 10, "tags": ["a"] }),
        json!({ "kind": "audit", "score": 1.3, "tags": ["a"] }),
        json!({ "kind": "audit", "score": 2.5, "tags": ["a", "a"] }),
        json!({ "kind": "audit", "score": 2.5, "tags": ["BAD"] }),
        json!({ "kind": "audit", "score": 2.5, "tags": ["a"], "extra": "not-bool" }),
        json!({ "kind": "audit", "score": 6.0, "tags": ["a"] }),
    ] {
        assert!(
            validate_value_against_schema(&bad, &rich_schema).is_err(),
            "expected schema failure for {bad}"
        );
    }

    let choice_q = DecisionQuestion {
        name: "pick".to_owned(),
        kind: DecisionQuestionType::Choice,
        instructions: "Choose one".to_owned(),
        choices: Some(vec![
            DecisionChoice {
                value: "a".to_owned(),
                description: None,
            },
            DecisionChoice {
                value: "b".to_owned(),
                description: None,
            },
        ]),
        levels: None,
    };

    let ans = validate_answer(
        &choice_q,
        &json!({
            "type": "choice",
            "choice": "a",
            "confidence": null,
            "probabilities": null
        }),
    )
    .expect("null probabilities accepted");
    assert!(matches!(
        ans,
        DecisionAnswer::Choice {
            confidence: None,
            probabilities: None,
            ..
        }
    ));
}

#[test]
fn decision_cache_evicts_expired_and_excess_scopes() {
    let cache = DecisionCache::new(Duration::from_millis(25), 4).with_max_scopes(2);
    let sample = codeberg_agent::decisions::DecisionResult {
        answers: vec![],
        usage: None,
    };

    cache.insert("run:1", "k1", sample.clone());
    cache.insert("run:2", "k2", sample.clone());
    assert_eq!(cache.scope_count(), 2);

    assert!(cache.get("run:1", "k1").is_some());
    cache.insert("run:3", "k3", sample.clone());
    assert_eq!(cache.scope_count(), 2);
    assert!(cache.get("run:2", "k2").is_none());
    assert!(cache.get("run:1", "k1").is_some());

    std::thread::sleep(Duration::from_millis(40));
    cache.insert("run:4", "k4", sample);
    assert_eq!(cache.scope_count(), 1);
}

#[tokio::test]
async fn direct_http_decision_dispatch_supports_openai_system_one_cloudflare_and_blocks_redirects()
{
    let captured = Arc::new(Mutex::new(Vec::<(String, String, Value)>::new()));
    let captured_clone = Arc::clone(&captured);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let captured = Arc::clone(&captured_clone);

            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];

                loop {
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        let header_str = String::from_utf8_lossy(&raw[..pos]);
                        let content_len = header_str
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                if k.eq_ignore_ascii_case("content-length") {
                                    v.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);

                        if raw.len() >= pos + 4 + content_len {
                            break;
                        }
                    }
                }

                let text = String::from_utf8_lossy(&raw);
                let (head, body_str) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_owned();
                let auth = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("authorization")
                            .then(|| v.trim().to_owned())
                    })
                    .unwrap_or_default();
                let body_json: Value = serde_json::from_str(body_str).unwrap_or(Value::Null);
                captured
                    .lock()
                    .unwrap()
                    .push((path.clone(), auth, body_json));

                let response = match path.as_str() {
                    "/openai" => {
                        let resp_body = json!({
                            "answers": [
                                { "name": "q1", "type": "predicate", "probability": 0.9, "confidence": 0.8 },
                                { "name": "q2", "type": "score", "score": 1 }
                            ],
                            "usage": {
                                "input_tokens": 50,
                                "output_tokens": 10,
                                "input_tokens_details": { "cached_tokens": 20, "cache_write_tokens": 5 }
                            }
                        })
                        .to_string();
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                            resp_body.len()
                        )
                    }
                    "/system-one" => {
                        let resp_body = json!({
                            "answers": {
                                "q1": { "type": "noul", "noul": 0.75 }
                            },
                            "usage": { "input_tokens": 12, "output_tokens": 4 }
                        })
                        .to_string();
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                            resp_body.len()
                        )
                    }
                    "/cloudflare" => {
                        let resp_body = json!({
                            "result": {
                                "answers": {
                                    "q1": { "type": "noul", "noul": 0.6 }
                                },
                                "usage": { "input_tokens": 8, "output_tokens": 2 }
                            }
                        })
                        .to_string();
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                            resp_body.len()
                        )
                    }
                    _ => "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1/openai\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
                };

                let _ = stream.write_all(response.as_bytes()).await;
            });
        }
    });

    let yaml = format!(
        r#"
providers:
  openai:
    decision_api: openai
    decision_endpoint: http://{addr}/openai
    decision_api_key_env: DEC_OPENAI_KEY
    models:
      dummy:
        model: gpt-5-mini
        label: Dummy
        context_window: 128000
        efforts: [low]
        inputs: [text]
    decision_models:
      oai:
        model: gpt-5-dec
        label: OpenAI
  sysone:
    decision_api: system-one
    decision_endpoint: http://{addr}/system-one
    decision_api_key_env: DEC_SYSONE_KEY
    decision_models:
      s1:
        model: s1-dec
        label: SysOne
  cf:
    decision_api: cloudflare
    decision_endpoint: http://{addr}/cloudflare
    decision_api_key_env: DEC_CF_KEY
    decision_models:
      worker:
        model: cf-dec
        label: CF
  cf_redir:
    decision_api: cloudflare
    decision_endpoint: http://{addr}/redirect
    decision_api_key_env: DEC_CF_KEY
    decision_models:
      redir:
        model: cf-dec
        label: Redir
decisions: openai:oai
"#
    );

    let reg = ModelRegistry::from_yaml(&yaml, Path::new(".")).expect("parse yaml");
    let catalog = DecisionCatalog::from_registry_all(&reg);
    let fallback = Arc::new(MockDecisionProvider::new(vec![]));
    let router = DecisionRouter::new(catalog, fallback.clone()).with_env_lookup(|key| match key {
        "DEC_OPENAI_KEY" => Some("sk-oai".into()),
        "DEC_SYSONE_KEY" => Some("sk-s1".into()),
        "DEC_CF_KEY" => Some("sk-cf".into()),
        _ => None,
    });

    let ctx = ToolCallContext::minimal("http-dec", CancellationToken::new());

    let oai_res = router
        .execute(
            DecisionToolInput {
                state: "Check PR".into(),
                questions: Some(vec![
                    predicate_q("q1"),
                    DecisionQuestion {
                        name: "q2".into(),
                        kind: DecisionQuestionType::Score,
                        instructions: "Score".into(),
                        choices: None,
                        levels: Some(vec!["Low".into(), "High".into()]),
                    },
                ]),
                files: None,
                model: Some("openai:oai".into()),
                response_schema: None,
            },
            &ctx,
        )
        .await
        .expect("openai ok");
    assert_eq!(oai_res.usage.as_ref().unwrap().cache_read_tokens, 20);
    assert_eq!(oai_res.usage.as_ref().unwrap().cache_write_tokens, 5);

    let s1_res = router
        .execute(
            DecisionToolInput {
                state: "Check S1".into(),
                questions: Some(vec![predicate_q("q1")]),
                files: None,
                model: Some("sysone:s1".into()),
                response_schema: None,
            },
            &ctx,
        )
        .await
        .expect("sysone ok");
    assert!(matches!(
        s1_res.answers[0],
        DecisionAnswer::Predicate { probability, .. } if (probability - 0.75).abs() < 1e-9
    ));

    let cf_res = router
        .execute(
            DecisionToolInput {
                state: "Check CF".into(),
                questions: Some(vec![predicate_q("q1")]),
                files: None,
                model: Some("cf:worker".into()),
                response_schema: None,
            },
            &ctx,
        )
        .await
        .expect("cf ok");
    assert!(matches!(
        cf_res.answers[0],
        DecisionAnswer::Predicate { probability, .. } if (probability - 0.6).abs() < 1e-9
    ));

    let redir_err = router
        .execute(
            DecisionToolInput {
                state: "Check redirect".into(),
                questions: Some(vec![predicate_q("q1")]),
                files: None,
                model: Some("cf_redir:redir".into()),
                response_schema: None,
            },
            &ctx,
        )
        .await
        .unwrap_err();
    assert_eq!(redir_err.code(), "decision_provider_error");
    assert_eq!(fallback.call_count(), 0);

    let reqs = captured.lock().unwrap();
    assert_eq!(reqs[0].1, "Bearer sk-oai");
    assert_eq!(
        reqs[0].2["questions"][1]["levels"],
        json!([{ "label": "Low" }, { "label": "High" }])
    );
    assert_eq!(reqs[1].2["questions"]["q1"]["type"], json!("noul"));
}
