use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use serde_json::{json, Value};
use std::fs;
use tower::ServiceExt;

#[tokio::test]
async fn worker_protocol_filters_and_independent_lexical_results() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("x.rs"), "fn needle() {}\n").unwrap();
    fs::write(dir.path().join("y.rs"), "fn retryHTTPServer2() {}\n").unwrap();
    let roots = format!("a\t{}", dir.path().display());
    for backend in ["mlx", "sentence-transformers"] {
        let worker = codeberg_d::WorkerConfig {
            cache: None,
            python: "python3".into(),
            script: concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/test/embed_worker_mock.py"
            )
            .into(),
            model: "fixture".into(),
            backend: backend.into(),
        };
        let app = codeberg_d::with_worker(&roots, Some(worker)).unwrap();
        let response = app
            .clone()
            .oneshot(
                Request::get("/search?q=needle&path_glob=x.rs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let result: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        let hits = result["results"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["symbol"], "needle");
        let score = hits[0]["score"].as_f64().unwrap();
        if backend == "mlx" {
            assert!(score > 0.9 && score < 1.0)
        } else {
            assert_eq!(score, 0.0);
            let response = app
                .clone()
                .oneshot(
                    Request::get("/search?q=where+is+http+server&k=1")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let result: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap())
                    .unwrap();
            assert_eq!(result["results"][0]["symbol"], "retryHTTPServer2");
            assert_eq!(result["results"][0]["score"], 0.0);
        }

        let req = json!({"name":"hybrid_search","args":{"query":"needle","min_score":1.0}});
        let response = app
            .oneshot(
                Request::post("/tools/call")
                    .body(Body::from(req.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let result: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(result["result"][0]["hit"]["id"], 0);
        assert_eq!(result["result"][0]["hit"]["path"], "x.rs");
    }
}

#[test]
fn identical_bodies_embed_once_across_files_and_restarts() {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let log = cache.path().join("log");
    for file in ["a.rs", "b.rs"] {
        fs::write(dir.path().join(file), "fn Shared() {}").unwrap();
    }
    let run = |model: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_codeberg-d"))
            .env("CODEBERG_ROOTS", format!("repo\t{}", dir.path().display()))
            .env("CODEBERG_HOME", cache.path())
            .env("CODEBERG_HTTP_PORT", "0")
            .env("CODEBERG_VECTOR", "true")
            .env("CBERG_MODEL", model)
            .env("CBERG_INDEX_PATH", cache.path().join("idx"))
            .env(
                "CBERG_EMBED_WORKER",
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/cmd/cberg-index/test/embed_log_worker.py"
                ),
            )
            .env("CBERG_EMBED_BACKEND", "mlx")
            .env("CBERG_TEST_EMBED_LOG", &log)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let _ = child.kill();
        child.wait().unwrap();
        assert!(line.starts_with("Listening"), "{line}");
    };
    run("model1");
    run("model1");
    assert_eq!(
        fs::read_to_string(&log).unwrap().matches("Shared").count(),
        1
    );
    fs::write(dir.path().join("b.rs"), "fn Changed() {}").unwrap();
    run("model1");
    assert_eq!(
        fs::read_to_string(&log).unwrap().matches("Changed").count(),
        1
    );
    run("model2");
    assert_eq!(
        fs::read_to_string(&log).unwrap().matches("Shared").count(),
        2
    );
}
