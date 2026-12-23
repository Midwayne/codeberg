use super::{call, request};
use serde_json::{json, Value};
use std::fs;

#[tokio::test]
async fn file_ranges_and_limits() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("f"), "hello world\nsecond\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let data = call(
        &app,
        "read_file",
        json!({"path":"f","start_line":2,"end_line":2}),
    )
    .await;
    assert_eq!(
        data,
        json!({"content":"second","start_line":2,"end_line":2,"total_lines":3})
    );
    assert_eq!(
        call(&app, "wc", json!({"path":"f"})).await,
        json!({"words":3,"bytes":19,"lines":2})
    );
    assert_eq!(
        call(&app, "tail", json!({"path":"f","lines":1})).await["content"],
        "second"
    );
    assert_eq!(
        call(&app, "grep", json!({"pattern":"^sec"})).await[0]["line"],
        2
    );
}

#[tokio::test]
async fn rejects_escape_and_invalid_requests() {
    let root = tempfile::tempdir().unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.path().parent().unwrap(), root.path().join("link")).unwrap();
    for path in ["../x", "/", "link"] {
        if path == "link" && !cfg!(unix) {
            continue;
        }
        let err = request(
            &app,
            "/tools/call",
            json!({"name":"read_file","args":{"path":path}}),
            403,
        )
        .await;
        assert_eq!(err["code"], "FORBIDDEN");
    }

    for (url, status, code) in [
        ("/search", 400, "MISSING_QUERY"),
        ("/search?q=q&k=0", 400, "INVALID_K"),
        ("/search?q=q", 501, "NOT_IMPLEMENTED"),
    ] {
        assert_eq!(request(&app, url, Value::Null, status).await["code"], code);
    }
    assert_eq!(
        request(&app, "/tools/call", json!({"name":"search","args":{}}), 404).await["code"],
        "NOT_FOUND"
    );
}

#[tokio::test]
async fn read_file_streams_past_raw_limit_and_clamps_at_eof() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("f"),
        format!("{}\nlast", "a".repeat(5 * 1024 * 1024)),
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let first = call(&app, "read_file", json!({"path":"f"})).await;
    assert_eq!(first["content"].as_str().unwrap().len(), 65536);
    assert_eq!(first["truncated"], true);
    assert_eq!(first["total_lines"], 2);
    let last = call(&app, "read_file", json!({"path":"f","start_line":42})).await;
    assert_eq!(
        last,
        json!({"content":"last","start_line":2,"end_line":2,"total_lines":2})
    );
}

#[tokio::test]
async fn directory_and_glob_scope() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("vendor")).unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(root.path().join("src/x.rs"), "needle\n".repeat(205)).unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    assert_eq!(
        call(&app, "list_dir", json!({}))
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        call(&app, "tree", json!({"max_depth":1})).await,
        json!([{"path":"src","depth":1,"is_dir":true}])
    );
    assert_eq!(
        call(&app, "glob", json!({"pattern":"*.rs"})).await,
        json!([])
    );
    assert_eq!(
        call(&app, "glob", json!({"pattern":"**/*.rs"})).await,
        json!([{"repo":"a","path":"src/x.rs"}])
    );
    assert_eq!(
        call(
            &app,
            "grep",
            json!({"pattern":"needle","limit":999,"path_glob":"*.rs"})
        )
        .await
        .as_array()
        .unwrap()
        .len(),
        200
    );
}
