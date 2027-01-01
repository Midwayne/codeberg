use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use codeberg_agent::context::{is_spill_preview, ContextStore};
use codeberg_agent::tools::codebase::{
    build_codebase_registry, BatchTool, CodebaseToolOptions, SearchHit,
};
use codeberg_agent::{
    CodeSearchBackend, CodeSearchCatalog, CodeSearchError, CodeSearchResult, ToolCallContext,
    ToolExecutor, ToolOutcome, ToolSpec,
};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

type Handler = Arc<
    dyn Fn(&str, Value, CancellationToken) -> Result<CodeSearchResult, CodeSearchError>
        + Send
        + Sync,
>;
type BatchHandler = Arc<
    dyn Fn(
            Vec<(String, Value)>,
            CancellationToken,
        ) -> Result<Vec<Result<Value, CodeSearchError>>, CodeSearchError>
        + Send
        + Sync,
>;

type CallItem = (String, Value);
type RecordedBatchCalls = Arc<Mutex<Vec<Vec<CallItem>>>>;

struct MockBackend {
    catalog: CodeSearchCatalog,
    calls: Arc<Mutex<Vec<CallItem>>>,
    batch_calls: RecordedBatchCalls,
    handler: Option<Handler>,
    batch_handler: Option<BatchHandler>,
    hang_forever: bool,
    last_cancel: Arc<Mutex<Option<CancellationToken>>>,
}

impl MockBackend {
    fn with_tools(names: &[&str]) -> Self {
        let tools = names
            .iter()
            .map(|name| ToolSpec {
                name: (*name).to_owned(),
                description: format!("{name} tool"),
                input_schema: json!({ "type": "object", "properties": {} }),
                read_only: true,
                title: None,
            })
            .collect();

        Self {
            catalog: CodeSearchCatalog {
                tools,
                batch_names: vec![
                    "get_chunk".to_owned(),
                    "file_outline".to_owned(),
                    "find_symbol".to_owned(),
                    "search_graph".to_owned(),
                ],
                spill_names: vec!["read_file".to_owned(), "grep".to_owned()],
            },
            calls: Arc::new(Mutex::new(Vec::new())),
            batch_calls: Arc::new(Mutex::new(Vec::new())),
            handler: None,
            batch_handler: None,
            hang_forever: false,
            last_cancel: Arc::new(Mutex::new(None)),
        }
    }
}

#[async_trait]
impl CodeSearchBackend for MockBackend {
    async fn list_tools(&self) -> Result<CodeSearchCatalog, CodeSearchError> {
        Ok(self.catalog.clone())
    }

    async fn health(&self) -> Result<Value, CodeSearchError> {
        Ok(json!({ "status": "ok", "ready": true }))
    }

    async fn call_tool(
        &self,
        name: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<CodeSearchResult, CodeSearchError> {
        self.calls
            .lock()
            .unwrap()
            .push((name.to_owned(), args.clone()));

        if self.hang_forever {
            *self.last_cancel.lock().unwrap() = Some(cancel.clone());
            cancel.cancelled().await;

            return Err(CodeSearchError::new(499, "CANCELLED", "stopped"));
        }

        match &self.handler {
            Some(handler) => handler(name, args, cancel),
            None => Err(CodeSearchError::new(404, "NOT_FOUND", "unhandled tool")),
        }
    }

    async fn call_batch(
        &self,
        calls: Vec<(String, Value)>,
        cancel: CancellationToken,
    ) -> Result<Vec<Result<Value, CodeSearchError>>, CodeSearchError> {
        self.batch_calls.lock().unwrap().push(calls.clone());

        match &self.batch_handler {
            Some(handler) => handler(calls, cancel),
            None => Err(CodeSearchError::new(500, "INTERNAL", "batch unset")),
        }
    }
}

fn hit_json(repo: &str, id: u64, path: &str, score: f64) -> Value {
    json!({
        "id": id,
        "repo": repo,
        "path": path,
        "symbol": format!("sym_{id}"),
        "start_line": 1,
        "end_line": 4,
        "score": score,
        "snippet": "code snippet"
    })
}

fn full_catalog_names() -> &'static [&'static str] {
    &[
        "repos",
        "search",
        "hybrid_search",
        "grep",
        "read_file",
        "find_symbol",
        "get_chunk",
        "file_outline",
        "find_references",
        "search_graph",
        "trace_path",
        "list_dir",
        "tree",
        "get_architecture",
    ]
}

#[tokio::test]
async fn registry_hides_raw_search_and_exposes_all_codebase_tools() {
    let backend = Arc::new(MockBackend::with_tools(full_catalog_names()));
    let registry = build_codebase_registry(backend, CodebaseToolOptions::default())
        .await
        .unwrap();

    let names: BTreeSet<String> = registry.names().into_iter().collect();

    assert!(!names.contains("search"));

    for expected in [
        "repos",
        "hybrid_search",
        "search_code",
        "grep",
        "read_file",
        "find_symbol",
        "get_chunk",
        "file_outline",
        "find_references",
        "search_graph",
        "trace_path",
        "list_dir",
        "repo_map",
        "batch_lookup",
        "search_bundle",
    ] {
        assert!(names.contains(expected), "missing tool {expected}");
    }
}

#[tokio::test]
async fn search_code_expands_top_three_by_budget_and_overlap_and_survives_chunk_failure() {
    let mut mock = MockBackend::with_tools(full_catalog_names());
    let calls = Arc::clone(&mock.calls);

    mock.handler = Some(Arc::new(|name, args, _| match name {
        "hybrid_search" => Ok(CodeSearchResult::Value(json!([
            { "hit": hit_json("alpha", 1, "src/unrelated1.rs", 0.99), "final_score": 0.99 },
            { "hit": hit_json("alpha", 2, "src/unrelated2.rs", 0.98), "final_score": 0.98 },
            { "hit": hit_json("alpha", 3, "src/unrelated3.rs", 0.97), "final_score": 0.97 },
            { "hit": hit_json("alpha", 4, "src/obligation_metrics.rs", 0.96), "final_score": 0.96 },
        ]))),
        "get_chunk" => {
            let id = args["id"].as_u64().unwrap();

            if id == 2 {
                return Err(CodeSearchError::new(404, "NOT_FOUND", "chunk evicted"));
            }

            Ok(CodeSearchResult::Value(json!({
                "body": id.to_string().repeat(4_000),
                "truncated": false
            })))
        }
        _ => Err(CodeSearchError::new(404, "NOT_FOUND", "unexpected")),
    }));

    let captured: Arc<Mutex<Vec<SearchHit>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_hits = Arc::clone(&captured);
    let opts = CodebaseToolOptions {
        on_search_results: Some(Arc::new(move |hits| {
            sink_hits.lock().unwrap().extend_from_slice(hits);
        })),
        ..CodebaseToolOptions::default()
    };

    let registry = build_codebase_registry(Arc::new(mock), opts).await.unwrap();
    let ctx = ToolCallContext::minimal("t-1", CancellationToken::new());
    let outcome = registry
        .execute(
            "search_code",
            json!({ "query": "obligation metrics" }),
            &ctx,
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok outcome, got {outcome:?}");
    };
    let rows = output.as_array().unwrap();

    assert_eq!(rows.len(), 4);
    assert_eq!(captured.lock().unwrap().len(), 4);
    // Hit 4 matched both query terms in its path, displacing hit 3 in expansion selection.
    assert_eq!(rows[0]["body"].as_str().unwrap().len(), 2_500);
    assert_eq!(rows[0]["truncated"], true);
    assert!(rows[1].get("body").is_none());
    assert!(rows[2].get("body").is_none());
    assert_eq!(rows[3]["body"].as_str().unwrap().len(), 2_500);
    assert_eq!(
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == "get_chunk")
            .count(),
        3
    );
}

#[tokio::test]
async fn search_code_falls_back_to_lexical_when_embeddings_are_absent() {
    let mut mock = MockBackend::with_tools(&["repos", "grep", "find_symbol", "get_chunk"]);

    mock.handler = Some(Arc::new(|name, args, _| match name {
        "find_symbol" => {
            assert_eq!(args["name"], "parse_config");

            Ok(CodeSearchResult::Value(json!([hit_json(
                "demo",
                7,
                "src/config.rs",
                1.0
            )])))
        }
        "grep" => Ok(CodeSearchResult::Value(json!([
            { "repo": "demo", "path": "src/main.rs", "line": 12, "text": "parse_config();" }
        ]))),
        "get_chunk" => Ok(CodeSearchResult::Value(json!({
            "body": "fn parse_config() {}",
            "truncated": false
        }))),
        _ => Err(CodeSearchError::new(404, "NOT_FOUND", "unexpected")),
    }));

    let registry = build_codebase_registry(Arc::new(mock), CodebaseToolOptions::default())
        .await
        .unwrap();
    let ctx = ToolCallContext::minimal("t-lex", CancellationToken::new());
    let outcome = registry
        .execute(
            "search_code",
            json!({ "query": "how does parse_config work" }),
            &ctx,
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok, got {outcome:?}");
    };
    let rows = output.as_array().unwrap();

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], 7);
    assert_eq!(rows[0]["body"], "fn parse_config() {}");
    assert_eq!(rows[1]["id"], 0);
    assert_eq!(rows[1]["lines"], "12-12");
}

#[tokio::test]
async fn batch_lookup_uses_single_call_batch_preserves_order_and_spills_large_results() {
    let temp = tempfile::tempdir().unwrap();
    let store = Arc::new(ContextStore::open(temp.path()).unwrap());
    let mut mock = MockBackend::with_tools(full_catalog_names());
    let batch_calls = Arc::clone(&mock.batch_calls);

    mock.batch_handler = Some(Arc::new(|calls, _| {
        Ok(calls
            .into_iter()
            .enumerate()
            .map(|(i, (name, _))| {
                if i == 1 {
                    Err(CodeSearchError::new(404, "NOT_FOUND", "missing file"))
                } else if name == "get_chunk" {
                    Ok(json!({ "body": "a".repeat(20_000) }))
                } else {
                    Ok(json!([{ "symbol": "alpha" }]))
                }
            })
            .collect())
    }));

    let registry = build_codebase_registry(Arc::new(mock), CodebaseToolOptions::default())
        .await
        .unwrap();
    let mut ctx = ToolCallContext::minimal("t-batch", CancellationToken::new());
    ctx.context_store = Some(store);

    // Reject empty and >8 calls before hitting the backend.
    assert!(registry
        .execute("batch_lookup", json!({ "calls": [] }), &ctx)
        .await
        .is_error());
    assert!(registry
        .execute(
            "batch_lookup",
            json!({ "calls": vec![json!({ "tool": "find_symbol", "args": { "name": "x" } }); 9] }),
            &ctx
        )
        .await
        .is_error());
    assert!(batch_calls.lock().unwrap().is_empty());

    let outcome = registry
        .execute(
            "batch_lookup",
            json!({
                "calls": [
                    { "tool": "find_symbol", "args": { "name": "alpha" } },
                    { "tool": "file_outline", "args": { "repo": "demo", "path": "missing.rs" } },
                    { "tool": "get_chunk", "args": { "repo": "demo", "id": 1 } }
                ]
            }),
            &ctx,
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok, got {outcome:?}");
    };
    let rows = output.as_array().unwrap();

    assert_eq!(batch_calls.lock().unwrap().len(), 1);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["tool"], "find_symbol");
    assert_eq!(rows[0]["result"][0]["symbol"], "alpha");
    assert_eq!(rows[1]["error"], "NOT_FOUND: missing file");
    assert!(is_spill_preview(rows[2]["result"].as_str().unwrap()));
}

#[tokio::test]
async fn search_bundle_interleaves_bounds_keeps_partial_errors_and_skips_id_zero_expand() {
    let mut mock = MockBackend::with_tools(full_catalog_names());
    let calls = Arc::clone(&mock.calls);

    mock.handler = Some(Arc::new(|name, args, _| match name {
        "hybrid_search" => {
            let repo = args["repo"].as_str().unwrap();

            if repo == "broken" {
                return Err(CodeSearchError::new(503, "NOT_READY", "index building"));
            }

            if repo == "api" {
                return Ok(CodeSearchResult::Value(json!([
                    { "hit": hit_json("api", 1, "src/api-1.rs", 1.0), "final_score": 1.0 },
                    { "hit": hit_json("api", 0, "src/api-lex.rs", 0.9), "context": "lexical body", "context_truncated": false },
                    { "hit": hit_json("api", 1, "src/api-1.rs", 0.8), "final_score": 0.8 }
                ])));
            }

            Ok(CodeSearchResult::Value(json!([
                { "hit": hit_json("worker", 1, "src/w-1.rs", 1.0), "final_score": 1.0 }
            ])))
        }
        "get_chunk" => Ok(CodeSearchResult::Value(json!({
            "body": "x".repeat(5_000),
            "truncated": false
        }))),
        _ => Err(CodeSearchError::new(404, "NOT_FOUND", "unexpected")),
    }));

    let registry = build_codebase_registry(Arc::new(mock), CodebaseToolOptions::default())
        .await
        .unwrap();
    let ctx = ToolCallContext::minimal("t-bundle", CancellationToken::new());

    // Invalid plans fail before calling backend.
    for bad in [
        json!({ "code": "writeFile()" }),
        json!({ "queries": [] }),
        json!({ "queries": vec![json!({ "repo": "api", "query": "auth" }); 5] }),
        json!({ "queries": [{ "repo": "api", "query": "x".repeat(1_001) }] }),
    ] {
        assert!(registry
            .execute("search_bundle", bad, &ctx)
            .await
            .is_error());
    }
    assert!(calls.lock().unwrap().is_empty());

    let outcome = registry
        .execute(
            "search_bundle",
            json!({
                "queries": [
                    { "repo": "api", "query": "auth" },
                    { "repo": "worker", "query": "auth" },
                    { "repo": "broken", "query": "auth" }
                ]
            }),
            &ctx,
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok, got {outcome:?}");
    };
    let serialized = serde_json::to_string(&output).unwrap();
    let evidence = output["evidence"].as_array().unwrap();
    let keys: Vec<(&str, u64)> = evidence
        .iter()
        .map(|row| (row["repo"].as_str().unwrap(), row["id"].as_u64().unwrap()))
        .collect();

    assert!(serialized.len() <= 10_000);
    assert_eq!(keys, vec![("api", 1), ("worker", 1), ("api", 0)]);
    assert_eq!(evidence[2]["body"], "lexical body");
    assert_eq!(output["errors"][0]["repo"], "broken");
    assert_eq!(output["errors"][0]["stage"], "search");

    // `get_chunk` must only be called for id > 0 (api#1 and worker#1).
    let chunk_calls: Vec<u64> = calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "get_chunk")
        .map(|(_, args)| args["id"].as_u64().unwrap())
        .collect();

    assert_eq!(chunk_calls.len(), 2);
    assert!(chunk_calls.iter().all(|&id| id > 0));
}

#[tokio::test]
async fn catalog_tools_propagate_errors_spill_large_outputs_and_handle_backend_spill() {
    let temp = tempfile::tempdir().unwrap();
    let store = Arc::new(ContextStore::open(temp.path()).unwrap());
    let mut mock = MockBackend::with_tools(full_catalog_names());

    mock.handler = Some(Arc::new(|name, args, _| match name {
        "read_file" => Ok(CodeSearchResult::Value(Value::String("L".repeat(15_000)))),
        "grep" => Ok(CodeSearchResult::Spill(json!({
            "digest": "abcd",
            "head": "first match",
            "tail": "last match",
            "count": 42
        }))),
        "find_symbol" if args["name"] == "boom" => {
            Err(CodeSearchError::new(503, "NOT_READY", "index building"))
        }
        _ => Err(CodeSearchError::new(404, "NOT_FOUND", "missing")),
    }));

    let registry = build_codebase_registry(Arc::new(mock), CodebaseToolOptions::default())
        .await
        .unwrap();
    let mut ctx = ToolCallContext::minimal("t-spill", CancellationToken::new());
    ctx.context_store = Some(store);

    let read_out = registry
        .execute("read_file", json!({ "path": "big.txt" }), &ctx)
        .await;
    let ToolOutcome::Ok { output, .. } = read_out else {
        panic!("expected ok, got {read_out:?}");
    };
    assert!(is_spill_preview(output.as_str().unwrap()));

    let grep_out = registry
        .execute("grep", json!({ "pattern": "x" }), &ctx)
        .await;
    let ToolOutcome::Ok { output, .. } = grep_out else {
        panic!("expected ok, got {grep_out:?}");
    };
    assert!(is_spill_preview(output["preview"].as_str().unwrap()));

    let err_out = registry
        .execute("find_symbol", json!({ "name": "boom" }), &ctx)
        .await;
    assert_eq!(err_out, ToolOutcome::error("NOT_READY", "index building"));
}

#[tokio::test]
async fn tool_timeout_cancels_child_token_and_reports_timeout_error() {
    let mock = Arc::new(MockBackend {
        hang_forever: true,
        ..MockBackend::with_tools(full_catalog_names())
    });
    let last_cancel = Arc::clone(&mock.last_cancel);
    let opts = CodebaseToolOptions {
        timeout: Some(Duration::from_millis(40)),
        ..CodebaseToolOptions::default()
    };

    let registry = build_codebase_registry(mock, opts).await.unwrap();
    let ctx = ToolCallContext::minimal("t-timeout", CancellationToken::new());
    let outcome = registry.execute("repos", json!({}), &ctx).await;

    match outcome {
        ToolOutcome::Error { code, .. } => assert_eq!(code, "timeout"),
        other => panic!("expected timeout error, got {other:?}"),
    }

    let token = last_cancel
        .lock()
        .unwrap()
        .clone()
        .expect("backend call should have recorded child token");
    assert!(token.is_cancelled());
}

#[tokio::test]
async fn parent_cancellation_stops_tool_and_reports_cancelled() {
    let mock = Arc::new(MockBackend {
        hang_forever: true,
        ..MockBackend::with_tools(full_catalog_names())
    });
    let last_cancel = Arc::clone(&mock.last_cancel);
    let registry = build_codebase_registry(mock, CodebaseToolOptions::default())
        .await
        .unwrap();
    let parent = CancellationToken::new();
    let trigger = parent.clone();

    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(25)).await;
        trigger.cancel();
    });

    let ctx = ToolCallContext::minimal("t-cancel", parent);
    let outcome = registry.execute("repos", json!({}), &ctx).await;

    match outcome {
        ToolOutcome::Error { code, .. } => assert_eq!(code, "cancelled"),
        other => panic!("expected cancelled error, got {other:?}"),
    }

    let token = last_cancel
        .lock()
        .unwrap()
        .clone()
        .expect("backend call should have recorded child token");
    assert!(token.is_cancelled());
}

#[tokio::test]
async fn repo_map_combines_trees_and_records_partial_architecture_failure() {
    let mut mock = MockBackend::with_tools(&["repos", "tree", "get_architecture"]);

    mock.handler = Some(Arc::new(|name, _, _| match name {
        "repos" => Ok(CodeSearchResult::Value(json!([
            { "key": "demo", "root": "/tmp/demo" }
        ]))),
        "tree" => Ok(CodeSearchResult::Value(json!([
            { "path": "src", "kind": "dir" }
        ]))),
        "get_architecture" => Err(CodeSearchError::new(
            501,
            "GRAPH_DISABLED",
            "graph disabled",
        )),
        _ => Err(CodeSearchError::new(404, "NOT_FOUND", "unexpected")),
    }));

    let registry = build_codebase_registry(Arc::new(mock), CodebaseToolOptions::default())
        .await
        .unwrap();
    let ctx = ToolCallContext::minimal("t-map", CancellationToken::new());
    let outcome = registry.execute("repo_map", json!({}), &ctx).await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok, got {outcome:?}");
    };

    assert_eq!(output["repos"][0]["repo"], "demo");
    assert_eq!(output["repos"][0]["tree"][0]["path"], "src");
    assert_eq!(output["errors"][0]["stage"], "architecture");
}

#[tokio::test]
async fn catalog_on_result_receives_unspilled_value_and_search_bundle_supports_dense_mode() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(ContextStore::open(dir.path()).unwrap());
    let seen_raw = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let seen_clone = Arc::clone(&seen_raw);

    let mut mock = MockBackend::with_tools(&["search", "read_file", "get_chunk"]);
    let calls = Arc::clone(&mock.calls);
    let huge_body = "z".repeat(40_000);
    let huge_clone = huge_body.clone();

    mock.handler = Some(Arc::new(move |name, _args, _| match name {
        "read_file" => Ok(CodeSearchResult::Value(json!({ "content": huge_clone }))),
        "search" => Ok(CodeSearchResult::Value(json!([hit_json(
            "repo-a",
            7,
            "src/dense.rs",
            0.91
        )]))),
        "get_chunk" => Ok(CodeSearchResult::Value(json!({
            "body": "fn dense() {}",
            "truncated": false
        }))),
        _ => Err(CodeSearchError::new(404, "NOT_FOUND", "unexpected")),
    }));

    let opts = CodebaseToolOptions {
        on_tool_result: Some(Arc::new(move |name, val| {
            seen_clone
                .lock()
                .unwrap()
                .push((name.to_owned(), val.clone()));
        })),
        ..CodebaseToolOptions::default()
    };

    let registry = build_codebase_registry(Arc::new(mock), opts).await.unwrap();
    let mut ctx = ToolCallContext::minimal("t-spill", CancellationToken::new());
    ctx.context_store = Some(Arc::clone(&store));

    let read_out = registry
        .execute("read_file", json!({ "path": "big.rs" }), &ctx)
        .await;
    let ToolOutcome::Ok { output, .. } = read_out else {
        panic!("expected ok read_file, got {read_out:?}");
    };
    assert!(is_spill_preview(output.as_str().expect("spilled string")));

    {
        let recorded = seen_raw.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "read_file");
        assert_eq!(
            recorded[0].1["content"].as_str().unwrap().len(),
            huge_body.len()
        );
    }

    let bundle_out = registry
        .execute(
            "search_bundle",
            json!({ "queries": [{ "repo": "repo-a", "query": "dense" }] }),
            &ctx,
        )
        .await;
    let ToolOutcome::Ok { output: bundle, .. } = bundle_out else {
        panic!("expected ok search_bundle, got {bundle_out:?}");
    };
    assert_eq!(bundle["evidence"][0]["path"], "src/dense.rs");
    assert!(calls
        .lock()
        .unwrap()
        .iter()
        .any(|(name, _)| name == "search"));
}

#[tokio::test]
async fn batch_tool_runs_read_only_tools_concurrently_and_isolates_errors() {
    let mut mock = MockBackend::with_tools(&["read_file", "grep"]);
    mock.handler = Some(Arc::new(|name, args, _| match name {
        "read_file" => Ok(CodeSearchResult::Value(json!({ "read": args["path"] }))),
        "grep" => Ok(CodeSearchResult::Value(
            json!({ "pattern": args["pattern"] }),
        )),
        _ => Err(CodeSearchError::new(404, "NOT_FOUND", "unexpected")),
    }));

    let registry = build_codebase_registry(Arc::new(mock), CodebaseToolOptions::default())
        .await
        .unwrap();
    let batch = BatchTool::new(registry);
    let ctx = ToolCallContext::minimal("t-batch", CancellationToken::new());

    let outcome = batch
        .execute(
            json!({
                "calls": [
                    { "tool": "read_file", "args": { "path": "a.rs" } },
                    { "tool": "grep", "args": { "pattern": "foo" } },
                    { "tool": "batch_lookup", "args": {} }
                ]
            }),
            &ctx,
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok batch, got {outcome:?}");
    };
    let arr = output.as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert_eq!(arr[0]["result"]["read"], "a.rs");
    assert_eq!(arr[1]["result"]["pattern"], "foo");
    assert!(arr[2]["error"]
        .as_str()
        .unwrap()
        .contains("unknown or non-batchable"));
}
