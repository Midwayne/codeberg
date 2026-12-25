use super::{call, request};
use serde_json::json;
use std::fs;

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
        (
            "tsconfig.json",
            r#"{/* options */ "compilerOptions":{"strict":true}, "include":["src"]}"#,
            vec!["compilerOptions", "include"],
        ),
        ("tail.json", r#"{"a":1} trailing garbage"#, vec!["a", ""]),
        ("bad.json", "{ foo: 1 }", vec![""]),
        (
            "flow.yaml",
            "inline:{ nested: true }\nnormal:\n  value: 1\n",
            vec!["", "normal"],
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
async fn outlines_keep_top_level_functions_and_skip_local_bindings() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("lib.ts"),"export const load = async (id: string) => {\n const inner = () => id;\n return inner();\n};\nconst square = (n: number) => n*n;\nconst limit=5;").unwrap();
    fs::write(
        dir.path().join("lib.js"),
        "export const handler = function(req) { return req; };\nconst twice = x => x*2;",
    )
    .unwrap();
    fs::write(
        dir.path().join("lib.c"),
        "char **grid_new(void) {return 0;}\nint *lookup(void) {return 0;}",
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", dir.path().display())).unwrap();
    for (file, names) in [
        ("lib.ts", ["load", "square"]),
        ("lib.js", ["handler", "twice"]),
        ("lib.c", ["grid_new", "lookup"]),
    ] {
        let outline = call(&app, "file_outline", json!({"repo":"a","path":file})).await;
        assert_eq!(outline.as_array().unwrap().len(), 2, "{outline}");
        for (i, name) in names.iter().enumerate() {
            assert_eq!(outline[i]["symbol"], *name);
            assert_eq!(outline[i]["kind"], "function");
        }
    }
}

#[tokio::test]
async fn long_sections_preserve_their_names_and_data_files_fall_back_to_windows() {
    let root = tempfile::tempdir().unwrap();
    let key = "a".repeat(150);
    let large = format!(
        "{{\n \"{key}\": [\n{}0],\n \"{key}b\": true\n}}",
        "1,\n".repeat(210)
    );
    fs::write(root.path().join("large.json"), large).unwrap();
    let pairs = (0..300)
        .map(|i| format!("\"key{i}\":{i}"))
        .collect::<Vec<_>>();
    fs::write(
        root.path().join("data.json"),
        format!("{{\n{}\n}}", pairs.join(",\n")),
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let chunks = call(
        &app,
        "file_outline",
        json!({"repo":"a","path":"large.json"}),
    )
    .await;
    assert_eq!(chunks[0]["symbol"], key);
    assert_eq!(chunks[1]["symbol"], key);
    assert_eq!(chunks[2]["symbol"], format!("{key}b"));
    assert_eq!(
        chunks[0]["end_line"].as_u64().unwrap() + 1,
        chunks[1]["start_line"]
    );
    let windows = call(&app, "file_outline", json!({"repo":"a","path":"data.json"})).await;
    let windows = windows.as_array().unwrap();
    assert!(windows.len() < 10 && windows.iter().all(|w| w["kind"] == "window"));
    assert_eq!(windows.last().unwrap()["end_line"], 302);
}

#[tokio::test]
async fn dense_outlines_survive_control_characters_and_unreadable_neighbors() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("binary.go"), [0xff, 0xfe]).unwrap();
    let padding = "x".repeat(600);
    let source = (0..200)
        .map(|i| format!("func Dense{i}() {{\n\t// \x0c\x1b {padding}\n}}\n"))
        .collect::<String>();
    fs::write(
        root.path().join("main.go"),
        format!("package main\n{source}"),
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let outline = call(&app, "file_outline", json!({"repo":"a","path":"main.go"})).await;
    assert_eq!(outline.as_array().unwrap().len(), 200);
    assert_eq!(outline[199]["symbol"], "Dense199");
    let symbols = call(&app, "find_symbol", json!({"name":"Dense","limit":200})).await;
    assert_eq!(symbols.as_array().unwrap().len(), 64);
    let last = call(
        &app,
        "get_chunk",
        json!({"repo":"a","id":outline[199]["id"]}),
    )
    .await;
    assert_eq!(
        last["body"],
        format!("func Dense199() {{\n\t// \x0c\x1b {padding}\n}}")
    );
}

async fn wait_ready(app: &axum::Router) {
    for _ in 0..100 {
        if request(app, "/health", serde_json::Value::Null, 200).await["ready"] == true {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("index did not become ready");
}

#[tokio::test]
async fn restart_reuses_unchanged_ids_and_reconciles_offline_edits_without_vectors() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let config = format!("app\t{}", root.path().display());
    let edited = root.path().join("b.rs");
    let removed = root.path().join("a.rs");

    fs::write(&removed, "fn removed() {}").unwrap();
    fs::write(&edited, "fn old() {}").unwrap();
    let stamp = fs::metadata(&edited).unwrap().modified().unwrap();
    fs::write(root.path().join("c.rs"), "fn stable() { old(); }").unwrap();

    let app = codeberg_d::startup(home.path(), &config, None).unwrap();
    wait_ready(&app).await;
    let hits = call(&app, "find_symbol", json!({"name":"stable"})).await;
    let id = hits[0]["id"].as_u64().unwrap();
    drop(app);

    fs::remove_file(removed).unwrap();
    fs::write(&edited, "fn new() {}").unwrap();
    fs::File::open(edited).unwrap().set_modified(stamp).unwrap();
    fs::write(root.path().join("d.rs"), "fn added() {}").unwrap();

    let app = codeberg_d::catalog(home.path(), None).unwrap();
    wait_ready(&app).await;
    let hits = call(&app, "find_symbol", json!({"name":"stable"})).await;
    assert_eq!(hits[0]["id"], id);
    let chunk = call(&app, "get_chunk", json!({"repo":"app","id":id})).await;
    assert_eq!(chunk["body"], "fn stable() { old(); }");

    for name in ["old", "removed"] {
        assert_eq!(
            call(&app, "find_symbol", json!({"name":name})).await,
            json!([])
        );
    }
    for name in ["new", "added"] {
        let hits = call(&app, "find_symbol", json!({"name":name})).await;
        assert!(hits[0]["id"].as_u64().unwrap() > id);
    }
}

#[tokio::test]
async fn batch_keeps_lookup_order_and_individual_failures() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.rs"), "fn hello() {}").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let lookup = json!({"name":"file_outline","args":{"repo":"a","path":"a.rs"}});
    let body = json!({"calls":[lookup,{"name":"read_file","args":{}},lookup]});
    let result = request(&app, "/tools/batch", body, 200).await;
    assert_eq!(result["results"][0]["result"][0]["symbol"], "hello");
    assert_eq!(result["results"][1]["code"], "INVALID_ARGS");
    assert_eq!(result["results"][2], result["results"][0]);
}
