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
    assert_eq!(hops[0]["resolution"], "textual");
    assert_eq!(hops[0]["confidence"], 0.9);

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

fn commit_fixture(root: &std::path::Path) {
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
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
            .current_dir(root)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
}

#[tokio::test]
async fn diff_hunks_separate_direct_and_indirect_changes() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("lib.rs");
    fs::write(&file, "fn a() { b(); }\nfn b() {}\n").unwrap();
    commit_fixture(root.path());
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
            || hops[0]["resolution"] != "import"
            || hops[0]["confidence"] != 0.95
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
async fn references_share_a_limit_and_deduplicate_by_repository_path_and_line() {
    let parent = tempfile::tempdir().unwrap();
    let a = tempfile::Builder::new()
        .prefix("child")
        .tempdir_in(parent.path())
        .unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(
        a.path().join("lib.rs"),
        "fn caller() { target(); }\nfn target() {}",
    )
    .unwrap();
    fs::write(b.path().join("lib.rs"), "// target\n// target_extra").unwrap();
    let app = codeberg_d::app(&format!(
        "parent\t{}\na\t{}\nb\t{}",
        parent.path().display(),
        a.path().display(),
        b.path().display()
    ))
    .unwrap();
    let all = call(&app, "find_references", json!({"symbol":"target"})).await;
    assert_eq!(all["graph"][0]["src_repo"], "a");
    assert_eq!(all["graph"][0]["line"], 1);
    assert_eq!(all["matches"].as_array().unwrap().len(), 2);
    assert_eq!(all["matches"][0]["line"], 2);
    assert_eq!(all["matches"][1]["repo"], "b");
    assert_eq!(all["matches"][1]["line"], 1);
    assert_eq!(all["limit_reached"], false);

    let nested = call(
        &app,
        "find_references",
        json!({"symbol":"target","repo":"parent"}),
    )
    .await;
    assert_eq!(nested["graph"], all["graph"]);
    assert_eq!(nested["matches"], json!([all["matches"][0]]));

    for limit in [1, 2] {
        let page = call(
            &app,
            "find_references",
            json!({"symbol":"target","limit":limit}),
        )
        .await;
        assert_eq!(page["graph"], all["graph"]);
        assert_eq!(page["matches"].as_array().unwrap().len(), limit - 1);
        assert_eq!(page["limit_reached"], true);
    }
    let scoped = call(
        &app,
        "find_references",
        json!({"symbol":"target","repo":"b"}),
    )
    .await;
    assert_eq!(scoped["source"], "grep");
    assert_eq!(scoped["matches"], json!([all["matches"][1]]));
}

#[tokio::test]
async fn trace_starts_from_one_of_several_definitions_and_can_leave_the_selected_directory() {
    let dir = tempfile::tempdir().unwrap();
    for (folder, callee) in [("left", "read"), ("right", "write")] {
        fs::create_dir(dir.path().join(folder)).unwrap();
        fs::write(
            dir.path().join(folder).join("lib.rs"),
            format!("fn run() {{ {callee}(); }}"),
        )
        .unwrap();
    }
    fs::write(dir.path().join("io.rs"), "fn read() {}\nfn write() {}").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", dir.path().display())).unwrap();

    // Common names have many definitions; the first one is traced.
    let first = call(&app, "trace_path", json!({"name":"run","direction":"out"})).await;
    assert_eq!(first[0]["src_path"], "left/lib.rs");

    let edges = call(
        &app,
        "trace_path",
        json!({"name":"run","path_prefix":"right","direction":"out"}),
    )
    .await;
    assert_eq!(edges.as_array().unwrap().len(), 1);
    assert_eq!(edges[0]["dst_name"], "write");
    assert_eq!(edges[0]["dst_path"], "io.rs");

    let missing = super::request(
        &app,
        "/tools/call",
        json!({"name":"trace_path","args":{"name":"absent"}}),
        404,
    )
    .await;
    assert!(missing["message"]
        .as_str()
        .unwrap()
        .contains("search_graph"));
}

#[tokio::test]
async fn trace_asks_for_a_repo_only_when_definitions_span_repositories() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    for dir in [&first, &second] {
        fs::write(dir.path().join("lib.rs"), "fn run() {}").unwrap();
    }
    let config = format!(
        "one\t{}\ntwo\t{}",
        first.path().display(),
        second.path().display()
    );
    let app = codeberg_d::app(&config).unwrap();

    let error = super::request(
        &app,
        "/tools/call",
        json!({"name":"trace_path","args":{"name":"run"}}),
        400,
    )
    .await;
    assert!(error["message"].as_str().unwrap().contains("pass repo"));
    call(&app, "trace_path", json!({"name":"run","repo":"two"})).await;
}

#[tokio::test]
async fn diff_keeps_identically_named_callers_in_other_repositories() {
    let api = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    fs::write(api.path().join("go.mod"), "module example.com/api\n").unwrap();
    fs::write(
        api.path().join("main.go"),
        "package api\nimport db \"example.com/storage\"\nfunc Save() { db.Save() }",
    )
    .unwrap();
    fs::write(
        storage.path().join("go.mod"),
        "module example.com/storage\n",
    )
    .unwrap();
    let file = storage.path().join("main.go");
    fs::write(
        &file,
        "package storage\nfunc Save() {}\nfunc Keep() {}\nfunc Remove() {}\n",
    )
    .unwrap();
    commit_fixture(storage.path());

    fs::write(
        &file,
        "package storage\nfunc Save() { return }\nfunc Keep() {}\nfunc Remove() {\n return\n}\n",
    )
    .unwrap();
    let app = codeberg_d::app(&format!(
        "api\t{}\nstorage\t{}",
        api.path().display(),
        storage.path().display()
    ))
    .unwrap();
    let impact = call(&app, "detect_changes", json!({"repo":"storage"})).await;
    let direct = impact["direct"].as_array().unwrap();
    let names: Vec<_> = direct
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Save", "Remove"]);
    assert_eq!(impact["indirect"][0]["name"], "Save");
    assert_eq!(impact["indirect"][0]["repo"], "api");
}

#[tokio::test]
async fn ambiguous_names_link_every_candidate_at_lower_confidence() {
    let root = tempfile::tempdir().unwrap();
    for file in ["a.c", "b.c", "c.c", "d.c"] {
        fs::write(root.path().join(file), "int helper(void) { return 0; }\n").unwrap();
    }
    fs::write(
        root.path().join("main.c"),
        "int main(void) { return helper(); }\n",
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let hops = call(&app, "trace_path", json!({"name":"main","direction":"out"})).await;
    let hops = hops.as_array().unwrap();

    assert_eq!(hops.len(), 4);
    assert!(
        hops.iter().all(|hop| hop["confidence"] == 0.5625),
        "{hops:?}"
    );
}

#[tokio::test]
async fn references_include_inheritance_and_report_unavailable_sources() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("shapes.ts"),
        "export class Shape {}\nexport class Square extends Shape {}\n",
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let refs = call(&app, "find_references", json!({"symbol":"Shape"})).await;
    assert_eq!(refs["graph"][0]["kind"], "inherits");
    assert_eq!(refs["graph"][0]["src_name"], "Square");

    let bad_glob = call(
        &app,
        "find_references",
        json!({"symbol":"Shape","path_glob":"["}),
    )
    .await;
    assert_eq!(bad_glob["graph"].as_array().unwrap().len(), 1);
    assert!(bad_glob["lexical_error"]
        .as_str()
        .unwrap()
        .contains("invalid glob"));
}

#[tokio::test]
async fn architecture_names_languages_bounds_lists_and_counts_imported_calls() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("util.h"), "int helper(void);\n").unwrap();
    fs::write(root.path().join("README.md"), "# Notes\n").unwrap();
    fs::write(root.path().join("util.ts"), "export function save() {}\n").unwrap();
    fs::write(root.path().join("decoy.ts"), "export function save() {}\n").unwrap();
    let callers: String = (0..12)
        .map(|i| format!("export function main{i}() {{ save(); }}\n"))
        .collect();
    fs::write(
        root.path().join("main.ts"),
        format!("import {{ save }} from './util';\n{callers}export function main() {{}}\n"),
    )
    .unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let arch = call(&app, "get_architecture", json!({"hub_limit":1000})).await;
    let languages: Vec<_> = arch["languages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| &l["lang"])
        .collect();
    assert_eq!(languages, [&json!("typescript"), &json!("c")]);

    // Import linking resolves each call to util.ts alone.
    assert_eq!(arch["hubs"][0]["path"], "util.ts");
    assert_eq!(arch["hubs"][0]["degree"], 12);
    assert!(arch["hubs"].as_array().unwrap().len() <= 64);
    assert_eq!(arch["entrypoints"].as_array().unwrap().len(), 1);
}
