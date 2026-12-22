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
    fs::write(dir.path().join("y.rs"), "fn other() {}\n").unwrap();
    let roots = format!("a\t{}", dir.path().display());
    for backend in ["mlx", "sentence-transformers"] {
        let worker = codeberg_d::WorkerConfig {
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
            assert_eq!(score, 0.0)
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
