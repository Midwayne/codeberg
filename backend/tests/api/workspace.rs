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
    #[cfg(unix)]
    std::os::unix::fs::symlink(&nested, dir.path().join("alias")).unwrap();
    let app = codeberg_d::app(&format!(
        "outer\t{}\ninner\t{}",
        dir.path().display(),
        nested.display()
    ))
    .unwrap();

    let mut glob = json!({"repo":"outer","pattern":"**/*.rs"});
    assert_eq!(call(&app, "glob", glob.clone()).await, json!([]));

    glob["repo"] = json!("inner");
    assert_eq!(call(&app, "glob", glob).await[0]["path"], "main.rs");

    for key in [None, Some("outer"), Some("inner")] {
        let mut pattern = json!({"pattern":"needle","path_glob":"*.rs"});
        let mut symbol = json!({"symbol":"needle","path_glob":"*.rs"});

        if let Some(repo) = key {
            pattern["repo"] = json!(repo);
            symbol["repo"] = json!(repo);
        }

        let grep = call(&app, "grep", pattern).await;
        let references = call(&app, "find_references", symbol).await;

        for hits in [&grep, &references["matches"]] {
            assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
            assert_eq!(hits[0]["repo"], "inner");
            assert_eq!(hits[0]["path"], "main.rs");
        }
    }

    // The nested root is listed as a folder; its files belong to it.
    let tree = call(&app, "tree", json!({"repo":"outer"})).await;
    let paths: Vec<_> = tree
        .as_array()
        .unwrap()
        .iter()
        .map(|n| &n["path"])
        .collect();
    assert!(paths.contains(&&json!("lib")), "{tree}");
    assert!(
        !paths
            .iter()
            .any(|p| p.as_str().unwrap().starts_with("lib/")),
        "{tree}"
    );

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
async fn ignore_files_apply_to_grep_only_inside_git_and_never_to_glob_or_tree() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".gitignore"), "ignored.rs\n").unwrap();
    fs::create_dir_all(dir.path().join("vendor/dep")).unwrap();
    fs::write(dir.path().join("vendor/dep/lib.rs"), "fn needle() {}").unwrap();
    fs::write(dir.path().join("ignored.rs"), "fn needle() {}").unwrap();
    fs::write(dir.path().join("build"), "needle").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", dir.path().display())).unwrap();

    let paths = |value: Value| {
        let mut paths: Vec<_> = value
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| hit["path"].as_str().unwrap().to_owned())
            .collect();
        paths.sort();
        paths
    };

    // Outside a Git repository ripgrep ignores .gitignore, and committed
    // vendor folders and files named like skipped folders stay visible.
    let expected = ["build", "ignored.rs", "vendor/dep/lib.rs"];
    assert_eq!(
        paths(call(&app, "grep", json!({"pattern":"needle"})).await),
        expected
    );
    assert_eq!(
        paths(call(&app, "glob", json!({"pattern":"**/*.rs"})).await),
        expected[1..]
    );

    std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    assert_eq!(
        paths(call(&app, "grep", json!({"pattern":"needle"})).await),
        ["build", "vendor/dep/lib.rs"]
    );
    assert_eq!(
        paths(call(&app, "glob", json!({"pattern":"*.rs"})).await),
        ["ignored.rs"]
    );
}

#[tokio::test]
async fn grep_previews_minified_lines_and_distinguishes_literal_from_invalid_regex() {
    let dir = tempfile::tempdir().unwrap();
    let data = format!("[{}\r\nother\r\n[abc]\r\n[def]", "a".repeat(520));
    fs::write(dir.path().join("data"), data).unwrap();
    let app = codeberg_d::app(&format!("a\t{}", dir.path().display())).unwrap();
    let hits = call(
        &app,
        "grep",
        json!({"pattern":"[","literal":true,"limit":2}),
    )
    .await;
    let preview = hits[0]["text"].as_str().unwrap();
    assert!(preview.starts_with("[aaa") && preview.ends_with("[... omitted end of long line]"));
    assert_eq!(
        hits[1],
        json!({"repo":"a","line":3,"path":"data","text":"[abc]"})
    );
    assert_eq!(
        call(&app, "grep", json!({"pattern":"absent"})).await,
        json!([])
    );
    // Model tool calls send null optional fields and stray keys.
    call(
        &app,
        "grep",
        json!({"pattern":"other","limit":null,"unknown":true}),
    )
    .await;

    for args in [
        json!({"pattern":"["}),
        json!({"pattern":"a","limit":"1"}),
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

#[tokio::test]
async fn repo_selection_aliases_isolation_and_recovery_hints() {
    let alpha = tempfile::tempdir().unwrap();
    let beta = tempfile::tempdir().unwrap();
    fs::write(alpha.path().join("only-a.txt"), "alpha\n").unwrap();
    fs::write(beta.path().join("only-b.txt"), "beta\n").unwrap();
    fs::create_dir(alpha.path().join("dir")).unwrap();

    let single = codeberg_d::app(&format!("alpha\t{}", alpha.path().display())).unwrap();
    for repo in ["", "root", "alpha"] {
        call(
            &single,
            "read_file",
            json!({"repo":repo,"path":"only-a.txt"}),
        )
        .await;
    }

    let config = format!(
        "alpha\t{}\nbeta\t{}",
        alpha.path().display(),
        beta.path().display()
    );
    let app = codeberg_d::app(&config).unwrap();
    let error = |args: Value, status| {
        let app = app.clone();
        async move {
            let body = json!({"name":"read_file","args":args});
            request(&app, "/tools/call", body, status).await["message"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };

    assert!(error(json!({"path":"only-a.txt"}), 404)
        .await
        .contains("available: alpha, beta"));
    assert!(error(json!({"repo":"gamma","path":"x"}), 404)
        .await
        .contains("unknown repo"));
    assert!(error(json!({"repo":"alpha","path":"only-b.txt"}), 404)
        .await
        .contains("only-b.txt"));
    assert!(error(json!({"repo":"alpha","path":"dir"}), 404)
        .await
        .contains("use list_dir"));

    let files = call(&app, "glob", json!({"repo":"beta","pattern":"*.txt"})).await;
    assert_eq!(files, json!([{"repo":"beta","path":"only-b.txt"}]));
}

#[tokio::test]
async fn glob_caps_results_at_five_hundred() {
    let root = tempfile::tempdir().unwrap();
    for i in 0..510 {
        fs::write(root.path().join(format!("file{i:03}.txt")), "x").unwrap();
    }
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let files = call(&app, "glob", json!({"pattern":"file*.txt"})).await;
    assert_eq!(files.as_array().unwrap().len(), 500);
}

#[tokio::test]
async fn history_names_deleted_files_and_paths_may_step_back_inside_the_repo() {
    let root = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(root.path())
            .output()
            .unwrap()
    };
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(root.path().join("src/gone.rs"), "fn gone() {}\n").unwrap();
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "add gone"]);
    fs::remove_file(root.path().join("src/gone.rs")).unwrap();
    git(&["commit", "-qam", "remove gone"]);
    fs::write(root.path().join("lib.rs"), "fn lib() {}\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let log = call(&app, "git_log", json!({"path":"src/gone.rs"})).await;
    assert_eq!(log[0]["subject"], "remove gone");

    let read = call(&app, "read_file", json!({"path":"src/../lib.rs"})).await;
    assert_eq!(read["content"], "fn lib() {}\n");

    let blame = request(
        &app,
        "/tools/call",
        json!({"name":"git_blame","args":{"path":"src/gone.rs"}}),
        500,
    )
    .await;
    assert!(
        blame["message"].as_str().unwrap().contains("git blame"),
        "{blame}"
    );
}
