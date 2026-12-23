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
                "/tests/fixtures/embed_worker_mock.py"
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
        assert_eq!(result["result"][0]["context"], "fn needle() {}\n");
        assert_eq!(result["result"][0]["context_start_line"], 1);
        assert!(
            (result["result"][0]["final_score"].as_f64().unwrap() - 1.01 / 61.0).abs() < 0.000001
        );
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
    let calls = cache.path().join("calls");
    fs::write(dir.path().join("third.rs"), "fn Third() {}").unwrap();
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
                    "/tests/fixtures/embed_log_worker.py"
                ),
            )
            .env("CBERG_EMBED_BACKEND", "mlx")
            .env("CBERG_TEST_EMBED_LOG", &log)
            .env("CBERG_TEST_EMBED_CALLS", &calls)
            .env("CBERG_EMBED_BATCH", "2")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address = line.trim().strip_prefix("Listening on ").unwrap();
        let mut ready = false;
        for _ in 0..100 {
            use std::io::{Read, Write};
            let mut socket = std::net::TcpStream::connect(address).unwrap();
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            socket
                .write_all(b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n")
                .unwrap();
            let mut text = String::new();
            socket.read_to_string(&mut text).unwrap();
            if text.contains(r#""ready":true"#) {
                ready = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = child.kill();
        child.wait().unwrap();
        assert!(ready);
    };
    run("model1");
    assert_eq!(fs::read_to_string(&calls).unwrap(), "2 0\n");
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

#[tokio::test]
async fn project_serves_files_while_worker_loads() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("lib.rs"), "fn lookup() {}").unwrap();
    let script = home.path().join("worker.py");
    fs::write(
        &script,
        format!(
            "import time,runpy\ntime.sleep(0.6)\nrunpy.run_path({:?})",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/embed_worker_mock.py"
            )
        ),
    )
    .unwrap();
    let cfg = codeberg_d::WorkerConfig {
        cache: None,
        backend: "mlx".into(),
        python: "python3".into(),
        model: "fixture".into(),
        script: script.to_str().unwrap().into(),
    };
    let app = codeberg_d::startup(
        home.path(),
        &format!("a\t{}", root.path().display()),
        Some(cfg),
    )
    .unwrap();
    let health = || async {
        let response = app
            .clone()
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        serde_json::from_slice::<Value>(&to_bytes(response.into_body(), 4096).await.unwrap())
            .unwrap()
    };
    assert_eq!(health().await["indexing"], true);
    let req = json!({"name":"read_file","args":{"path":"lib.rs"}});
    let response = app
        .clone()
        .oneshot(
            Request::post("/tools/call")
                .body(Body::from(req.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let result: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(result["result"]["content"], "fn lookup() {}");
    for _ in 0..40 {
        if health().await["chunks"] == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(health().await["indexing"], true);
    let req = json!({"name":"find_symbol","args":{"name":"lookup"}});
    let resp = app
        .clone()
        .oneshot(
            Request::post("/tools/call")
                .body(Body::from(req.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200, "symbols must work before model startup");
    for _ in 0..80 {
        if health().await["ready"] == true {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(health().await["chunks"], 1);
}
