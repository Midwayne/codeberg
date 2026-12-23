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
