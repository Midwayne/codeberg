//! Import resolution across languages and project roots.

use super::call;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, body) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
}

fn targets(hops: &Value, kind: &str) -> Vec<String> {
    hops.as_array()
        .unwrap()
        .iter()
        .filter(|hop| hop["kind"] == kind)
        .map(|hop| {
            format!(
                "{}:{}",
                hop["dst_path"].as_str().unwrap(),
                hop["dst_name"].as_str().unwrap()
            )
        })
        .collect()
}

async fn trace_out(app: &axum::Router, name: &str, kind: &str, repo: &str) -> Value {
    let args = json!({"name":name,"direction":"out","edge_kind":kind,"max_depth":1,"repo":repo});
    call(app, "trace_path", args).await
}

#[tokio::test]
async fn python_imports_prefer_the_importers_root_when_module_names_repeat() {
    let app_root = tempfile::tempdir().unwrap();
    let lib_root = tempfile::tempdir().unwrap();
    write(
        app_root.path(),
        &[
            ("util.py", "def save():\n    pass\n"),
            ("other.py", "def save():\n    pass\n"),
            (
                "main.py",
                "from util import save\n\ndef run():\n    save()\n",
            ),
        ],
    );
    write(lib_root.path(), &[("util.py", "def save():\n    pass\n")]);
    let config = format!(
        "app\t{}\nlib\t{}",
        app_root.path().display(),
        lib_root.path().display()
    );
    let app = codeberg_d::app(&config).unwrap();

    let calls = trace_out(&app, "run", "calls", "app").await;
    assert_eq!(targets(&calls, "calls"), ["util.py:save"]);
    assert_eq!(calls[0]["dst_repo"], "app");

    let imports = trace_out(&app, "main.py", "imports", "app").await;
    assert_eq!(targets(&imports, "imports"), ["util.py:util.py"]);
}

#[tokio::test]
async fn rust_use_paths_resolve_to_module_files_including_pub_use_and_modules() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        &[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            (
                "src/lib.rs",
                "pub mod util;\npub mod other;\npub use crate::util::save;\n",
            ),
            ("src/util.rs", "pub fn save() {}\npub fn load() {}\n"),
            ("src/other.rs", "pub fn save() {}\npub fn load() {}\n"),
            (
                "src/run.rs",
                "use crate::util::save;\nfn run() { save(); }\n",
            ),
            (
                "src/whole.rs",
                "use crate::util;\nfn whole() { util::load(); }\n",
            ),
        ],
    );
    let app = codeberg_d::app(&format!("app\t{}", root.path().display())).unwrap();

    assert_eq!(
        targets(&trace_out(&app, "run", "calls", "").await, "calls"),
        ["src/util.rs:save"]
    );
    assert_eq!(
        targets(&trace_out(&app, "whole", "calls", "").await, "calls"),
        ["src/util.rs:load"]
    );

    let reexport = trace_out(&app, "lib.rs", "imports", "").await;
    assert!(targets(&reexport, "imports").contains(&"src/util.rs:util.rs".to_owned()));
}

#[tokio::test]
async fn javascript_imports_find_typescript_sources_package_subpaths_and_bare_mains() {
    let app_root = tempfile::tempdir().unwrap();
    let ui_root = tempfile::tempdir().unwrap();
    let kit_root = tempfile::tempdir().unwrap();
    write(
        app_root.path(),
        &[
            ("button.tsx", "export function Button() {}\n"),
            ("decoy.tsx", "export function Button() {}\n"),
            (
                "main.ts",
                "import { Button } from './button.jsx';\nimport { theme } from 'ui/styles/theme';\nimport { kit } from 'kit';\nexport function run() { Button(); theme(); kit(); }\n",
            ),
        ],
    );
    write(
        ui_root.path(),
        &[
            ("package.json", r#"{"name":"ui","main":"index.js"}"#),
            ("styles/theme.ts", "export function theme() {}\n"),
        ],
    );
    write(
        kit_root.path(),
        &[
            ("package.json", r#"{"name":"kit","main":"lib/index"}"#),
            ("lib/index.ts", "export function kit() {}\n"),
        ],
    );
    let config = format!(
        "app\t{}\nui\t{}\nkit\t{}",
        app_root.path().display(),
        ui_root.path().display(),
        kit_root.path().display()
    );
    let app = codeberg_d::app(&config).unwrap();

    let mut calls = targets(&trace_out(&app, "run", "calls", "app").await, "calls");
    calls.sort();
    assert_eq!(
        calls,
        [
            "button.tsx:Button",
            "lib/index.ts:kit",
            "styles/theme.ts:theme"
        ]
    );
}

#[tokio::test]
async fn unresolved_imports_link_to_one_module_node_per_repository() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        &[
            (
                "a.go",
                "package app\n\nimport \"fmt\"\n\nfunc A() { fmt.Println() }\n",
            ),
            (
                "b.go",
                "package app\n\nimport \"fmt\"\n\nfunc B() { fmt.Println() }\n",
            ),
        ],
    );
    let app = codeberg_d::app(&format!("app\t{}", root.path().display())).unwrap();

    let importers = call(
        &app,
        "trace_path",
        json!({"name":"fmt","direction":"in","edge_kind":"imports"}),
    )
    .await;
    let sources: Vec<_> = importers
        .as_array()
        .unwrap()
        .iter()
        .map(|h| &h["src_name"])
        .collect();
    assert_eq!(sources, [&json!("a.go"), &json!("b.go")]);

    let refs = call(&app, "find_references", json!({"symbol":"fmt"})).await;
    assert_eq!(refs["graph"].as_array().unwrap().len(), 2);
}
