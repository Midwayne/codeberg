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
        ("/search?q=q&min_score=bad", 400, "INVALID_MIN_SCORE"),
        ("/search?q=q&min_score=NaN", 400, "INVALID_MIN_SCORE"),
        ("/search?q=q&min_score=1e99", 400, "INVALID_MIN_SCORE"),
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
    request(
        &app,
        "/tools/call",
        json!({"name":"wc","args":{"path":"f"}}),
        400,
    )
    .await;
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

#[tokio::test]
async fn nested_checkouts_are_scanned_once_by_the_owning_repository() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("lib");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("main.rs"), "fn needle() {}").unwrap();
    fs::write(dir.path().join(".gitignore"), "ignored.rs\n").unwrap();
    fs::write(dir.path().join("ignored.rs"), "fn needle() {}").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&nested, dir.path().join("alias")).unwrap();
    let app = codeberg_d::app(&format!(
        "outer\t{}\ninner\t{}",
        dir.path().display(),
        nested.display()
    ))
    .unwrap();
    for (tool, args) in [
        ("glob", json!({"pattern":"**/*.rs"})),
        ("grep", json!({"pattern":"needle","path_glob":"*.rs"})),
        ("tree", json!({})),
    ] {
        let mut args = args;
        args["repo"] = json!("outer");
        let outer = call(&app, tool, args.clone()).await;
        assert!(
            outer
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["path"] == ".gitignore"),
            "{outer}"
        );
        args["repo"] = json!("inner");
        assert_eq!(call(&app, tool, args).await[0]["path"], "main.rs");
    }
    let hits = call(&app, "find_symbol", json!({"name":"needle"})).await;
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["repo"], "inner");
    request(
        &app,
        "/tools/call",
        json!({"name":"read_file","args":{"path":"main.rs"}}),
        404,
    )
    .await;
}

#[tokio::test]
async fn grep_skips_minified_lines_and_distinguishes_literal_from_invalid_regex() {
    let dir = tempfile::tempdir().unwrap();
    let data = format!("[{}\r\nother\r\n[abc]\r\n[def]", "a".repeat(520));
    fs::write(dir.path().join("data"), data).unwrap();
    let app = codeberg_d::app(&format!("a\t{}", dir.path().display())).unwrap();
    let hits = call(
        &app,
        "grep",
        json!({"pattern":"[","literal":true,"limit":1}),
    )
    .await;
    assert_eq!(
        hits,
        json!([{"repo":"a","line":3,"path":"data","text":"[abc]"}])
    );
    assert_eq!(
        call(&app, "grep", json!({"pattern":"absent"})).await,
        json!([])
    );
    for args in [
        json!({"pattern":"["}),
        json!({"pattern":"a","limit":"1"}),
        json!({"pattern":"a","unknown":true}),
        json!({}),
    ] {
        let err = request(&app, "/tools/call", json!({"name":"grep","args":args}), 400).await;
        assert_eq!(err["code"], "INVALID_ARGS");
    }
}

#[tokio::test]
async fn path_globs_agree_across_dense_and_lexical_search() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("src/lib")).unwrap();
    for path in ["a.rs", "src/a.rs", "src/lib/x.rs", "src/x.py"] {
        let body = if path.ends_with(".py") {
            "def needle(): pass"
        } else {
            "fn needle() {}"
        };
        fs::write(root.path().join(path), body).unwrap();
    }
    let worker = codeberg_d::WorkerConfig {
        cache: None,
        python: "python3".into(),
        script: concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/embed_worker_mock.py"
        )
        .into(),
        model: "fixture".into(),
        backend: "mlx".into(),
    };
    let app =
        codeberg_d::with_worker(&format!("a\t{}", root.path().display()), Some(worker)).unwrap();

    for (pattern, expected) in [
        ("/a.rs", vec!["a.rs"]),
        ("!src/**", vec!["a.rs"]),
        ("*.rs", vec!["a.rs", "src/a.rs", "src/lib/x.rs"]),
        ("src/*.{rs,py}", vec!["src/a.rs", "src/x.py"]),
        ("src/**/[ax].rs", vec!["src/a.rs", "src/lib/x.rs"]),
        ("lib/*.rs", vec![]),
    ] {
        for tool in ["grep", "search"] {
            let field = if tool == "grep" { "pattern" } else { "query" };
            let hits = call(&app, tool, json!({(field):"needle","path_glob":pattern})).await;
            let mut paths: Vec<_> = hits
                .as_array()
                .unwrap()
                .iter()
                .map(|h| h["path"].as_str().unwrap())
                .collect();
            paths.sort();
            assert_eq!(paths, expected, "{tool} {pattern}");
        }
    }
}
