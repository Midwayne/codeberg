use codeberg_d::{read_citation, startup_with_registry};
use serde_json::json;
use std::fs;

#[test]
fn chooses_later_matching_line_without_reordering_other_copies() {
    let home = tempfile::tempdir().unwrap();
    let mut roots = String::new();
    for index in 0..10 {
        let root = home.path().join(index.to_string());
        fs::create_dir(&root).unwrap();
        fs::write(root.join("copy"), if index == 8 { "a\nb" } else { "a" }).unwrap();
        roots.push_str(&format!("r{index}\t{}\n", root.display()));
    }

    let result = read_citation(&roots, "copy", 2).unwrap().unwrap();
    assert_eq!(result["repo"], "r8");
    assert_eq!(
        result["alsoIn"],
        json!(["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r9"])
    );
}

#[test]
fn falls_back_to_literal_path_when_explicit_key_has_no_match() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir(home.path().join("x")).unwrap();
    fs::write(home.path().join("x/file"), "literal").unwrap();
    let roots = format!("x\t{}", home.path().display());

    let result = read_citation(&roots, "./x/file", 1).unwrap().unwrap();
    assert_eq!(result["path"], "x/file");
    assert_eq!(result["content"], "literal");
}

#[tokio::test]
async fn registry_reads_only_the_selected_project_without_creating_project_data_directories() {
    let home = tempfile::tempdir().unwrap();
    let first = "p-0000000000000001";
    let second = "p-0000000000000002";
    let mut projects = Vec::new();

    for id in [first, second] {
        let root = home.path().canonicalize().unwrap().join(id);
        fs::create_dir(&root).unwrap();
        fs::write(root.join("source"), id).unwrap();

        projects.push(json!({"id":id,"name":id,"roots":[{"key":"sample","root":root}]}));
    }

    let catalog = json!({"version":1,"legacyId":"","defaultId":first,"projects":projects});
    fs::write(home.path().join("projects.json"), catalog.to_string()).unwrap();
    let (_, registry) = startup_with_registry(home.path(), "", None).unwrap();

    for (selection, expected) in [(None, first), (Some(second), second)] {
        let source = registry
            .citation(selection, "source", 1)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(source["content"], expected);
    }

    let unknown = registry
        .citation(Some("p-0000000000000003"), "source", 1)
        .await
        .unwrap_err();
    assert_eq!(unknown.kind(), std::io::ErrorKind::NotFound);
    assert!(!home.path().join("projects").exists());
}

#[cfg(unix)]
#[test]
fn special_file_requires_delegation_instead_of_selecting_a_different_copy() {
    let home = tempfile::tempdir().unwrap();
    let first = home.path().join("first");
    let second = home.path().join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();

    let roots = format!("one\t{}\ntwo\t{}", first.display(), second.display());
    let _socket = std::os::unix::net::UnixListener::bind(first.join("source")).unwrap();
    fs::write(second.join("source"), "other copy").unwrap();

    for path in ["source", "one/source"] {
        let error = read_citation(&roots, path, 1).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    }

    let selected = read_citation(&roots, "two/source", 1).unwrap().unwrap();
    assert_eq!(selected["content"], "other copy");
}

#[tokio::test]
async fn registry_skips_missing_roots_but_rejects_ambiguous_live_roots() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().canonicalize().unwrap();
    let first = base.join("first");
    let second = base.join("second");
    fs::create_dir(&first).unwrap();
    fs::write(first.join("source"), "first").unwrap();

    let registry_for = |key: &str, path: &std::path::Path| {
        let id = "p-0000000000000001";
        let catalog = json!({
            "version": 1, "legacyId": "", "defaultId": id,
            "projects": [{
                "id": id, "name": "sample",
                "roots": [
                    {"key": "sample", "root": first},
                    {"key": key, "root": path}
                ]
            }]
        });

        fs::write(base.join("projects.json"), catalog.to_string()).unwrap();
        startup_with_registry(&base, "", None).unwrap().1
    };

    let registry = registry_for("sample", &second);
    let source = registry.citation(None, "source", 1).await.unwrap().unwrap();
    assert_eq!(source["content"], "first");

    fs::create_dir(&second).unwrap();
    for invalid in [
        registry,
        registry_for("other", &first),
        registry_for("", &second),
    ] {
        let error = invalid.citation(None, "source", 1).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[cfg(unix)]
    {
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&second, &alias).unwrap();
        let aliased = registry_for("other", &alias);

        let error = aliased.citation(None, "source", 1).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    }
}
