use crate::index::{watch::Changes, Index};
use crate::workspace::Repo;
use std::fs;

fn repo(root: &std::path::Path) -> [Repo; 1] {
    [Repo {
        key: "app".into(),
        root: root.to_owned(),
    }]
}

#[test]
fn non_utf8_sources_are_indexed_and_binary_files_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(
        root.join("latin1.c"),
        b"/* caf\xe9 */\nint run(void) { return 0; }",
    )
    .unwrap();
    fs::write(root.join("blob.c"), b"int x;\0\0\0").unwrap();

    let index = Index::default().refresh(&repo(&root)).unwrap();

    assert!(index.chunks().any(|chunk| chunk.symbol == "run"));
    assert!(!index.files.contains_key(&root.join("blob.c")));
}

#[test]
fn scoped_changes_revisit_only_their_paths_and_drop_deleted_trees() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("gone")).unwrap();
    fs::write(root.join("gone/a.rs"), "fn a() {}").unwrap();
    fs::write(root.join("kept.rs"), "fn kept() {}").unwrap();
    let repos = repo(&root);

    let first = Index::default().refresh(&repos).unwrap();
    fs::remove_dir_all(root.join("gone")).unwrap();
    fs::write(root.join("new.rs"), "fn fresh() {}").unwrap();
    // A change the watcher did not report stays invisible until a rescan.
    fs::write(root.join("unreported.rs"), "fn hidden() {}").unwrap();

    let changes = Changes::of([root.join("gone"), root.join("new.rs")]);
    let next = first.scan(&repos, &changes, None, false).unwrap();
    let symbols: Vec<_> = next.chunks().map(|chunk| chunk.symbol.as_str()).collect();

    assert_eq!(symbols, ["kept", "fresh"]);
}

#[test]
fn scans_report_progress_for_the_health_meter() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(root.join("a.rs"), "fn a() {}").unwrap();
    fs::write(root.join("b.md"), "# B").unwrap();

    let index = Index::default()
        .scan(&repo(&root), &Changes::everything(), None, false)
        .unwrap();

    let report = index.progress.report().unwrap();
    assert_eq!(report["phase"], "counting");
    assert_eq!(report["repo"], "app");
    assert_eq!(report["completed"], 2);
}
