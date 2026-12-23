use super::call;
use serde_json::json;
use std::fs;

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
    let rows: Vec<[String; 6]> =
        serde_json::from_str(include_str!("../fixtures/cross.json")).unwrap();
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
