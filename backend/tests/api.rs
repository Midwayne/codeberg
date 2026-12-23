use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use serde_json::{json, Value};
use std::fs;
use tower::ServiceExt;

async fn request(app: &Router, path: &str, body: Value, status: u16) -> Value {
    let req = Request::builder()
        .uri(path)
        .method(if body.is_null() { "GET" } else { "POST" })
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let code = res.status();
    let data = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(code, status, "{data:?}");
    serde_json::from_slice(&data).unwrap()
}

async fn call(app: &Router, name: &str, args: Value) -> Value {
    request(app, "/tools/call", json!({"name":name,"args":args}), 200).await["result"].take()
}

#[tokio::test]
async fn multi_root_lookup_round_trip() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("a.go"), "package main\nfunc Hello() {}\n").unwrap();
    fs::write(b.path().join("a.py"), "def hello():\n    return 4\n").unwrap();
    let app = codeberg_d::app(&format!(
        "a\t{}\nb\t{}",
        a.path().display(),
        b.path().display()
    ))
    .unwrap();

    let hits = call(&app, "find_symbol", json!({"name":"HELLO"})).await;
    assert_eq!(hits.as_array().unwrap().len(), 2);
    let outline = call(&app, "file_outline", json!({"repo":"a","path":"a.go"})).await;
    assert_eq!(outline[0]["symbol"], "Hello");
    let body = call(&app, "get_chunk", json!({"repo":"a","id":outline[0]["id"]})).await;
    assert_eq!(body["body"], "func Hello() {}");
    assert_eq!(body["start_line"], 2);
}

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
async fn watcher_removes_deleted_symbols_and_never_reuses_their_ids() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("lib.rs");
    fs::write(&path, "fn old() {}").unwrap();
    // Reproduce coarse timestamp resolution and tools that preserve mtimes.
    let stamp = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1234567890);
    fs::File::open(&path).unwrap().set_modified(stamp).unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let old = call(&app, "find_symbol", json!({"name":"old"})).await;
    assert_eq!(old[0]["symbol"], "old");

    fs::write(&path, "fn new() {}").unwrap();
    fs::File::open(&path).unwrap().set_modified(stamp).unwrap();
    for symbol in ["new", "gone"] {
        for _ in 0..60 {
            let hits = call(&app, "find_symbol", json!({"name":"new"})).await;
            if hits.as_array().unwrap().is_empty() == (symbol == "gone") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let hits = call(&app, "find_symbol", json!({"name":"new"})).await;
        assert_eq!(hits.as_array().unwrap().is_empty(), symbol == "gone");
        if symbol == "new" {
            fs::remove_file(&path).unwrap();
        }
    }
    request(
        &app,
        "/tools/call",
        json!({"name":"get_chunk","args":{"repo":"a","id":old[0]["id"]}}),
        404,
    )
    .await;
}

#[tokio::test]
async fn indexes_each_supported_grammar() {
    let root = tempfile::tempdir().unwrap();
    for (ext, code) in [
        ("py", "def test(): pass"),
        ("go", "package x\nfunc test() {}"),
        ("rs", "fn test() {}"),
        ("java", "class Example { void test() {} }"),
        ("kt", "fun test() {}"),
        ("c", "int test(void) {return 0;}"),
        ("js", "function test() {}"),
        ("ts", "function test(): void {}"),
        ("tsx", "const test = () => <div />;"),
        ("rb", "def test\nend"),
    ] {
        fs::write(root.path().join(format!("sample.{ext}")), code).unwrap();
    }
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let hits = call(&app, "find_symbol", json!({"name":"test"})).await;
    assert_eq!(hits.as_array().unwrap().len(), 10, "{hits}");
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

#[tokio::test]
async fn sections_respect_fences_and_top_level_keys() {
    let root = tempfile::tempdir().unwrap();
    let cases = [
        (
            "doc.md",
            "# Intro\n~~~\n# Hidden\n~~~\n## C# ###\n",
            vec!["Intro", "Intro > C#"],
        ),
        (
            "test.toml",
            "version = 1\n[server.http]\nport = 7\n[[peers]]\n",
            vec!["", "server.http", "peers"],
        ),
        (
            "test.yml",
            "server:\n  port: 7\n'client': true\n",
            vec!["server", "client"],
        ),
        (
            "test.json",
            r#"{"a": {"inner": true}, "b": [3,4]}"#,
            vec!["a", "b"],
        ),
        ("list.json", "[]", vec![""]),
    ];
    for (file, data, _) in &cases {
        fs::write(root.path().join(file), data).unwrap();
    }
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    for (file, _, expected) in cases {
        let hits = call(&app, "file_outline", json!({"repo":"a","path":file})).await;
        let names: Vec<_> = hits
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["symbol"].as_str().unwrap())
            .collect();
        assert_eq!(names, expected, "{file}");
    }
    assert_eq!(
        call(&app, "search_graph", json!({"name":"Intro"})).await,
        json!([])
    );
}

#[tokio::test]
async fn graph_distinguishes_calls_from_text_and_follows_two_hops() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("main.rs"),
        "fn main() { mid(); }\nfn mid() { leaf(); }\nfn leaf() {}\n// leaf()\n",
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let hops = call(&app, "trace_path", json!({"name":"leaf","direction":"in"})).await;
    assert_eq!(hops[0]["src_name"], "mid");
    assert_eq!(hops[0]["line"], 2);
    assert_eq!(hops[1]["src_name"], "main");
    assert_eq!(hops[1]["depth"], 2);

    let refs = call(&app, "find_references", json!({"symbol":"leaf"})).await;
    assert_eq!(refs["source"], "graph+grep");
    assert_eq!(refs["graph"].as_array().unwrap().len(), 1);
    assert_eq!(refs["matches"].as_array().unwrap().len(), 2);

    let arch = call(&app, "get_architecture", json!({})).await;
    assert_eq!(arch["hubs"][0]["name"], "mid");
    assert_eq!(arch["hubs"][0]["degree"], 2);
    assert_eq!(arch["entrypoints"][0]["name"], "main");
}

#[tokio::test]
async fn partial_symbol_lookup_and_missing_outline() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("x.rs"), "fn ParseConfig() {}").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    assert_eq!(
        call(&app, "find_symbol", json!({"name":"config"})).await[0]["symbol"],
        "ParseConfig"
    );
    request(
        &app,
        "/tools/call",
        json!({"name":"file_outline","args":{"repo":"a","path":"missing"}}),
        404,
    )
    .await;
}

#[tokio::test]
async fn catalog_isolates_routes_persists_and_rediscovers() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("child")).unwrap();
    fs::write(root.path().join("child/Cargo.toml"), "").unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    assert_eq!(
        request(&app, "/health", Value::Null, 200).await["status"],
        "idle"
    );
    let body = json!({"root":root.path(),"name":" first "});
    let p = request(&app, "/projects", body.clone(), 201).await;
    assert_eq!(p["name"], "first");
    assert_eq!(p["roots"][1]["key"], "child");
    assert_eq!(
        request(&app, "/projects", body, 409).await["project"]["id"],
        p["id"]
    );
    let id = p["id"].as_str().unwrap();
    let other = tempfile::tempdir().unwrap();
    let second = request(&app, "/projects", json!({"root":other.path()}), 201).await;
    let route = format!("/projects/{}/tools/call", second["id"].as_str().unwrap());
    let repos = request(&app, &route, json!({"name":"repos"}), 200).await;
    assert_eq!(
        repos["result"][0]["root"],
        json!(other.path().canonicalize().unwrap())
    );
    assert_eq!(
        call(&app, "repos", json!({})).await[0]["root"],
        json!(root.path().canonicalize().unwrap())
    );

    drop(app);
    fs::create_dir(root.path().join("next")).unwrap();
    fs::write(root.path().join("next/go.mod"), "").unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    let projects = request(&app, "/projects", Value::Null, 200).await;
    assert_eq!(projects["defaultId"], id);
    assert_eq!(
        projects["projects"][0]["roots"].as_array().unwrap().len(),
        3
    );
    assert_eq!(projects["vectorsEnabled"], false);

    let req = Request::patch(format!("/projects/{id}"))
        .header("origin", "https://example.org")
        .header("host", "localhost")
        .body(Body::from(r#"{"name":"unsafe"}"#))
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), 403);
}

#[tokio::test]
async fn read_only_pipelines_and_sed() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.go"), "package main\n// TODO\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let result = call(
        &app,
        "pipe",
        json!({"command":"rg -l TODO --glob '*.go' | head -1"}),
    )
    .await;
    assert_eq!(result["stdout"], "a.go\n");
    assert_eq!(result["exit_codes"], json!([0, 0]));
    let no_hits = call(&app, "pipe", json!({"command":"rg absent | wc -l"})).await;
    assert_eq!(no_hits["stdout"].as_str().unwrap().trim(), "0");
    assert_eq!(no_hits["exit_codes"], json!([1, 0]));

    let result = call(
        &app,
        "sed",
        json!({"path":"a.go","quiet":true,"script":"2p"}),
    )
    .await;
    assert_eq!(result["content"], "// TODO\n");
    for command in [
        "rg a > file",
        "rg --pre sh x",
        "rg a | sort -o file",
        "rg a | sed 's/a/b/w file'",
        "rg a | head /etc/passwd",
        "rg a; echo x",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            400,
        )
        .await;
    }
    request(
        &app,
        "/tools/call",
        json!({"name":"sed","args":{"path":"a.go","script":"1{w file}"}}),
        400,
    )
    .await;
    assert!(!root.path().join("file").exists());
}

#[tokio::test]
async fn diff_hunks_separate_direct_and_indirect_changes() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("lib.rs");
    fs::write(&file, "fn a() { b(); }\nfn b() {}\n").unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["add", "lib.rs"],
        vec![
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-qm",
            "fixture",
        ],
    ] {
        assert!(std::process::Command::new("git")
            .current_dir(root.path())
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    fs::write(&file, "fn a() { b(); }\nfn b() { return; }\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let changes = call(&app, "detect_changes", json!({})).await;
    assert_eq!(changes["fallback"], "working-tree-vs-HEAD");
    assert_eq!(changes["direct"][0]["name"], "b");
    assert_eq!(changes["indirect"][0]["name"], "a");
}

#[tokio::test]
async fn resource_history_and_client_validation() {
    let home = tempfile::tempdir().unwrap();
    let app = codeberg_d::monitor(Router::new(), home.path()).unwrap();
    let mut current = Value::Null;
    for _ in 0..100 {
        current = request(&app, "/resources", Value::Null, 200).await;
        if !current["current"].is_null() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(current["collector"], "daemon");
    assert_eq!(current["history"][0]["processes"], json!([]));
    assert!(current["current"]["processes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["pid"] == std::process::id()));
    let cursor = current["current"]["timestamp"].as_u64().unwrap();
    let subsequent = request(
        &app,
        &format!("/resources?after={cursor}"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(subsequent["history"], json!([]));
    request(
        &app,
        "/resources/clients",
        json!({"pid":std::process::id()}),
        400,
    )
    .await;
}

#[tokio::test]
async fn startup_roots_have_project_routes_and_stable_ids() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let roots = format!("app\t{}", dir.path().display());
    let app = codeberg_d::startup(home.path(), &roots, None).unwrap();
    let cat = request(&app, "/projects", Value::Null, 200).await;
    let id = cat["defaultId"].as_str().unwrap();
    assert_eq!(id.len(), 18);
    let route = format!("/projects/{id}/health");
    assert_eq!(
        request(&app, &route, Value::Null, 200).await["repos"][0]["key"],
        "app"
    );
    drop(app);
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    assert_eq!(
        request(&app, "/projects", Value::Null, 200).await["defaultId"],
        id
    );
}

#[tokio::test]
async fn picker_validates_method_origin_and_initial_path_before_launch() {
    let home = tempfile::tempdir().unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    let url = "/projects/pick-directory";
    request(&app, url, Value::Null, 405).await;
    request(&app, url, json!({"initialPath":"relative"}), 400).await;
    let req = Request::post(url)
        .header("origin", "https://example.org")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), 403);
}

// Same positive and decoy providers as core/cmd/cberg-index/test/test_workspace_graph.c.
#[tokio::test]
async fn imports_select_the_provider_across_project_roots() {
    let tmp = tempfile::tempdir().unwrap();
    let put = |repo: &str, file: &str, body: &str| {
        let path = tmp.path().join(repo).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    let mut config = String::new();
    for key in ["api", "storage", "decoy"] {
        put(key, "go.mod", &format!("module example.com/{key}\n"));
        config.push_str(&format!("{key}\t{}\n", tmp.path().join(key).display()));
    }
    put(
        "storage",
        "package.json",
        r#"{"name":"@quality/storage","exports":"./src/index.ts"}"#,
    );
    put("storage", "Cargo.toml", "[package]\nname = \"storage\"\n");
    let rows: Vec<[String; 6]> = serde_json::from_str(include_str!("cross.json")).unwrap();
    assert_eq!(rows.len(), 9);
    for [lang, _, path, src, target, body] in &rows {
        put("api", path, src);
        put("storage", target, body);
        match lang.as_str() {
            "python" => put("decoy", "other/api.py", body),
            "java" | "kotlin" => put(
                "decoy",
                target,
                &body.replace("package storage", "package other"),
            ),
            _ => put("decoy", target, body),
        }
    }
    let app = codeberg_d::app(&config).unwrap();
    let mut failures = vec![];
    for [lang, caller, path, _, target, _] in rows {
        let hops = call(
            &app,
            "trace_path",
            json!({"repo":"api","name":caller,"path_prefix":path,"direction":"out","max_depth":1}),
        )
        .await;
        if hops.as_array().unwrap().len() != 1
            || hops[0]["dst_repo"] != "storage"
            || hops[0]["dst_path"] != target
        {
            failures.push((lang, hops));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[tokio::test]
async fn type_edges_and_callback_values() {
    for (ext, text, edge, source, target) in [
        (
            "py",
            "class Base: pass\nclass Sub(Base): pass",
            "inherits",
            "Sub",
            "Base",
        ),
        (
            "js",
            "class Base {}\nclass Sub extends Base {}",
            "inherits",
            "Sub",
            "Base",
        ),
        (
            "ts",
            "interface Base {}\nclass Sub implements Base {}",
            "inherits",
            "Sub",
            "Base",
        ),
        (
            "java",
            "interface Base {}\nclass Sub implements Base {}",
            "inherits",
            "Sub",
            "Base",
        ),
        (
            "rb",
            "class Base\nend\nclass Sub < Base\nend",
            "inherits",
            "Sub",
            "Base",
        ),
        (
            "kt",
            "open class Base {}\nclass Sub : Base() {}",
            "inherits",
            "Sub",
            "Base",
        ),
        (
            "go",
            "package app\ntype Base struct {}\nfunc (b *Base) run() {}",
            "contains",
            "Base",
            "run",
        ),
        (
            "rs",
            "struct Base;\nimpl Base { fn run(&self) {} }",
            "contains",
            "Base",
            "run",
        ),
        (
            "go",
            "package app\nfunc handler() {}\nfunc run(){ register(handler) }",
            "references",
            "run",
            "handler",
        ),
        (
            "ts",
            "function handler() {}\nfunction run(){ register(handler) }",
            "references",
            "run",
            "handler",
        ),
        (
            "js",
            "function handler() {}\nfunction run(){ register(handler) }",
            "references",
            "run",
            "handler",
        ),
        (
            "js",
            "function handler() {}\nfunction run(){ handler() }",
            "references",
            "run",
            "",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(format!("test.{ext}")), text).unwrap();
        let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
        let hops = call(
            &app,
            "trace_path",
            json!({"edge_kind":edge,"name":source,"direction":"out"}),
        )
        .await;
        if target.is_empty() {
            assert_eq!(hops, json!([]));
        } else {
            assert_eq!(hops[0]["dst_name"], target, "{ext} {edge}: {hops}");
        }
    }
}

#[tokio::test]
async fn remove_legacy_project_index_and_optionally_history() {
    for mode in ["index", "all"] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let source = tmp.path().join("source");
        fs::create_dir_all(&source).unwrap();
        let app = codeberg_d::catalog(&home, None).unwrap();
        let added = request(&app, "/projects", json!({"root":source}), 201).await;
        let id = added["id"].as_str().unwrap();
        let dir = home.join("projects").join(id);
        fs::create_dir_all(dir.join("index")).unwrap();
        fs::write(dir.join("index/codeberg.usearch.chunks"), "old").unwrap();
        fs::write(dir.join("rust-index.rust-v1"), "new").unwrap();
        fs::write(dir.join("history"), "chat").unwrap();
        let res = app
            .oneshot(
                Request::delete(format!("/projects/{id}"))
                    .body(Body::from(json!({"mode":mode}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert!(!dir.join("index").exists() && !dir.join("rust-index.rust-v1").exists());
        assert_eq!(dir.join("history").exists(), mode == "index");
        assert!(source.is_dir());
    }
}

#[tokio::test]
async fn chained_text_filters_accept_only_stdin() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("data"), "a:cat\nb:dog\nc:dog\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", dir.path().display())).unwrap();
    for (command, out) in [
        (
            "cat data | cut -d: -f2 | sort -u | tr a-z A-Z | paste -sd, -",
            "CAT,DOG\n",
        ),
        ("cat data | grep -i DOG | wc -l", "2\n"),
        ("cat data | nl | tail -1", "     3\tc:dog\n"),
        (
            "cat data | cut -d: -f2 | uniq -c",
            "      1 cat\n      2 dog\n",
        ),
        ("cat data | sed -n '/dog/p'", "b:dog\nc:dog\n"),
    ] {
        let result = call(&app, "pipe", json!({"command":command})).await;
        let actual = result["stdout"].as_str().unwrap();
        // BSD and GNU utilities use different field widths for counts.
        if command.ends_with("uniq -c") || command.ends_with("wc -l") {
            let counts = |s: &str| {
                s.lines()
                    .map(str::trim_start)
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            assert_eq!(counts(actual), counts(out), "{command}");
        } else {
            assert_eq!(actual, out, "{command}");
        }
    }
    for command in [
        "cat data | cut -f1 /etc/passwd",
        "cat data | paste ../out",
        "cat data | uniq data out",
        "cat data | nl /etc/passwd",
        "cat data | grep x /etc/passwd",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            400,
        )
        .await;
    }
}

#[tokio::test]
async fn project_health_reports_missing_root_and_recovers() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("checkout");
    fs::create_dir(&dir).unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    let project = request(&app, "/projects", json!({"root":dir}), 201).await;
    let path = format!("/projects/{}/health", project["id"].as_str().unwrap());
    fs::remove_dir(&dir).unwrap();
    let health = request(&app, &path, Value::Null, 503).await;
    assert_eq!(health["ready"], false);
    assert_eq!(health["status"], "error");
    fs::create_dir(&dir).unwrap();
    request(&app, &path, Value::Null, 200).await;
}

#[test]
fn reject_unsafe_legacy_migration_owner() {
    let home = tempfile::tempdir().unwrap();
    fs::write(
        home.path().join("projects.json"),
        json!({"version":1,"defaultId":"","legacyId":"../outside","projects":[]}).to_string(),
    )
    .unwrap();
    assert!(codeberg_d::catalog(home.path(), None).is_err());
}

#[tokio::test]
async fn pipeline_expression_blocks_and_file_operands() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("input file"), "b 2\na 10\na 10\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    for (command, expected) in [
        (
            r"cat input\ file | sed '1,3{s/a/c/;}' | sort -r | uniq",
            "c 10\nb 2\n",
        ),
        ("sort -nr -k 2,2 'input file' | head -n1", "a 10\n"),
        (
            "sed -n -e '2,3{' -e 'y/a/A/' -e 'p' -e '}' 'input file'",
            "A 10\nA 10\n",
        ),
        ("grep -inw A 'input file' | cut -d: -f1", "2\n3\n"),
        ("rg --files -g '*file' | wc -l", "1\n"),
        (
            "cat 'input file' | tr -d ' ' | tail -n +2 | uniq -d",
            "a10\n",
        ),
        ("cat 'input file' | grep -o '[0-9]*' | sort -nu", "2\n10\n"),
    ] {
        let result = call(&app, "pipe", json!({"command":command})).await;
        assert_eq!(
            result["stdout"].as_str().unwrap().trim_start(),
            expected,
            "{command}"
        );
    }
    for script in [
        "{e id;}",
        "/x/{s/a/b/e;}",
        "/s/s/a/b/w out",
        "s;a;b;e",
        "1{1{e id}}",
        "{r secret;}",
        "{W out;}",
        "s/a/b/\ne id",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"sed","args":{"path":"input file","script":script}}),
            400,
        )
        .await;
    }
    for command in [
        "sort -roout",
        "sort --compress-program=id",
        "sort --files0-from=input",
        "sort --random-source=input",
        "rg -iz x",
        "sed -e '{' -e 'w out' -e '}'",
        "cat 'input file' | grep -f secret",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            400,
        )
        .await;
    }
    for command in [
        "rg --glob=/etc/* x",
        "rg -g../* x",
        "rg x ../outside",
        "cat /etc/passwd",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            403,
        )
        .await;
    }
    assert!(!root.path().join("out").exists());
    let result = call(
        &app,
        "sed",
        json!({"path":"input file","quiet":true,"script":r"/^b/,/^a/{s#\([0-9]\{1,\}\)#<\1>#p;}"}),
    )
    .await;
    assert_eq!(result["content"], "b <2>\na <10>\n");
}
