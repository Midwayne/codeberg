use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use codeberg_agent::context::{is_spill_preview, ContextStore};
use codeberg_agent::tools::codebase::{build_codebase_registry, CodebaseToolOptions};
use codeberg_agent::{CodeSearchBackend, ToolCallContext, ToolOutcome};
use codeberg_d::startup_with_registry;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

async fn wait_until_ready(backend: &dyn CodeSearchBackend) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);

    loop {
        let health = backend.health().await.expect("health call should succeed");

        if health["ready"] == true {
            return health;
        }

        assert!(
            Instant::now() < deadline,
            "timed out waiting for index ready: {health}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn seed_repo(root: &std::path::Path) {
    let src = root.join("src");
    fs::create_dir_all(&src).unwrap();

    fs::write(
        src.join("auth.rs"),
        concat!(
            "pub struct TokenValidator {\n",
            "    secret: String,\n",
            "}\n\n",
            "impl TokenValidator {\n",
            "    pub fn verify_session_token(&self, token: &str) -> bool {\n",
            "        !token.is_empty() && token.starts_with(&self.secret)\n",
            "    }\n",
            "}\n",
        ),
    )
    .unwrap();

    fs::write(
        src.join("lib.rs"),
        concat!(
            "pub mod auth;\n\n",
            "pub fn bootstrap_service() -> &'static str {\n",
            "    \"ready\"\n",
            "}\n",
        ),
    )
    .unwrap();

    fs::write(src.join("large.txt"), "Z".repeat(15_000)).unwrap();
}

#[tokio::test]
async fn in_process_codebase_tools_query_real_indexed_directory_without_tcp() {
    let home = tempfile::tempdir().unwrap();
    let repo_dir = tempfile::tempdir().unwrap();
    let context_dir = tempfile::tempdir().unwrap();
    seed_repo(repo_dir.path());

    let config = format!("demo\t{}", repo_dir.path().display());
    let (router, registry) = startup_with_registry(home.path(), &config, None).unwrap();

    let missing = registry
        .code_search_backend(Some("p-0000000000000000"))
        .await;
    assert_eq!(missing.err().unwrap().code, "NOT_FOUND");

    let backend = registry.code_search_backend(None).await.unwrap();
    let health = wait_until_ready(&backend).await;
    assert!(health["chunks"].as_u64().unwrap() > 0);

    let store = Arc::new(ContextStore::open(context_dir.path()).unwrap());
    let tools = build_codebase_registry(Arc::new(backend.clone()), CodebaseToolOptions::default())
        .await
        .unwrap();
    let mut ctx = ToolCallContext::minimal("in-proc", CancellationToken::new());
    ctx.context_store = Some(store);

    // 1. repos
    let ToolOutcome::Ok { output: repos, .. } = tools.execute("repos", json!({}), &ctx).await
    else {
        panic!("repos failed");
    };
    assert_eq!(repos[0]["key"], "demo");

    // 2. grep
    let ToolOutcome::Ok { output: grep, .. } = tools
        .execute(
            "grep",
            json!({ "pattern": "verify_session_token", "literal": true }),
            &ctx,
        )
        .await
    else {
        panic!("grep failed");
    };
    assert!(grep
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["path"] == "src/auth.rs"));

    // 3. read_file (small) and context spilling (large)
    let ToolOutcome::Ok {
        output: small_file, ..
    } = tools
        .execute(
            "read_file",
            json!({ "repo": "demo", "path": "src/lib.rs" }),
            &ctx,
        )
        .await
    else {
        panic!("read_file failed");
    };
    assert!(small_file["content"]
        .as_str()
        .unwrap()
        .contains("bootstrap_service"));

    let ToolOutcome::Ok {
        output: large_file, ..
    } = tools
        .execute(
            "read_file",
            json!({ "repo": "demo", "path": "src/large.txt" }),
            &ctx,
        )
        .await
    else {
        panic!("large read_file failed");
    };
    assert!(is_spill_preview(large_file.as_str().unwrap()));

    // 4. find_symbol
    let ToolOutcome::Ok {
        output: symbols, ..
    } = tools
        .execute(
            "find_symbol",
            json!({ "name": "verify_session_token" }),
            &ctx,
        )
        .await
    else {
        panic!("find_symbol failed");
    };
    let symbol_rows = symbols.as_array().unwrap();
    assert!(!symbol_rows.is_empty());
    let chunk_id = symbol_rows[0]["id"].as_u64().unwrap();
    assert!(chunk_id > 0);

    // 5. file_outline
    let ToolOutcome::Ok {
        output: outline, ..
    } = tools
        .execute(
            "file_outline",
            json!({ "repo": "demo", "path": "src/auth.rs" }),
            &ctx,
        )
        .await
    else {
        panic!("file_outline failed");
    };
    assert!(!outline.as_array().unwrap().is_empty());

    // 6. batch_lookup (one snapshot, partial failure preserved)
    let ToolOutcome::Ok { output: batch, .. } = tools
        .execute(
            "batch_lookup",
            json!({
                "calls": [
                    { "tool": "find_symbol", "args": { "name": "bootstrap_service" } },
                    { "tool": "get_chunk", "args": { "repo": "demo", "id": chunk_id } },
                    { "tool": "file_outline", "args": { "repo": "demo", "path": "src/missing.rs" } },
                    { "tool": "find_symbol", "args": { "name": "bootstrap_service" } }
                ]
            }),
            &ctx,
        )
        .await
    else {
        panic!("batch_lookup failed");
    };
    let batch_rows = batch.as_array().unwrap();
    assert_eq!(batch_rows.len(), 4);
    assert!(!batch_rows[0]["result"].as_array().unwrap().is_empty());
    assert!(batch_rows[1]["result"]["body"]
        .as_str()
        .unwrap()
        .contains("verify_session_token"));
    assert!(batch_rows[2].get("error").is_some());
    assert_eq!(batch_rows[3]["result"], batch_rows[0]["result"]);

    // 7. search_bundle (lexical fallback without ONNX embeddings)
    let ToolOutcome::Ok { output: bundle, .. } = tools
        .execute(
            "search_bundle",
            json!({
                "queries": [
                    { "repo": "demo", "query": "verify_session_token" }
                ]
            }),
            &ctx,
        )
        .await
    else {
        panic!("search_bundle failed");
    };
    let serialized = serde_json::to_string(&bundle).unwrap();
    assert!(serialized.len() <= 10_000);
    assert!(bundle["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|hit| hit["path"] == "src/auth.rs"));

    // 8. Live ProjectLease blocks index deletion while InProcessBackend is held.
    let catalog = registry.browser_catalog().unwrap();
    let project_id = catalog["defaultId"].as_str().unwrap().to_owned();
    let delete_req = || {
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/projects/{project_id}"))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"mode":"index"}"#))
            .unwrap()
    };

    let busy_res = router.clone().oneshot(delete_req()).await.unwrap();
    assert_eq!(busy_res.status(), StatusCode::CONFLICT);

    drop(tools);
    drop(backend);

    let ok_res = router.oneshot(delete_req()).await.unwrap();
    assert_eq!(ok_res.status(), StatusCode::OK);
}
