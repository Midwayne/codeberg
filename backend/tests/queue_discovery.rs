#![cfg(unix)]

use codeberg_d::discover_queues;
use serde_json::json;
use std::{fs, os::unix::fs::symlink, path::Path};

fn catalog(home: &Path, ids: &[&str]) {
    let projects: Vec<_> = ids
        .iter()
        .map(|id| json!({"id": id, "name": id, "roots": [{"key":"sample","root":home}]}))
        .collect();

    let data = json!({
        "version": 1, "projects": projects, "legacyId": "", "defaultId": ids[0]
    });
    fs::write(home.join("projects.json"), data.to_string()).unwrap();
}

#[test]
fn skips_missing_queues_and_reports_unsafe_paths_without_losing_later_projects() {
    let home = tempfile::tempdir().unwrap();
    let ids = [
        "p-0000000000000001",
        "p-0000000000000002",
        "p-0000000000000003",
        "p-0000000000000004",
    ];
    catalog(home.path(), &ids);
    let projects = home.path().join("projects");
    let sessions = |id: &str| projects.join(id).join("web-sessions");

    fs::create_dir_all(sessions(ids[3]).join(".jobs")).unwrap();
    symlink(ids[3], projects.join(ids[1])).unwrap();

    let folder = sessions(ids[2]).join(".schedules");
    fs::create_dir_all(&folder).unwrap();
    symlink(home.path().join("projects.json"), folder.join("queue.json")).unwrap();

    let result = discover_queues(home.path()).unwrap();
    assert_eq!(result.pending, [ids[3]]);
    assert_eq!(result.failed, [ids[1], ids[2]]);
    assert!(!sessions(ids[0]).exists());
}

#[test]
fn rejects_invalid_catalog_before_constructing_project_paths() {
    let home = tempfile::tempdir().unwrap();
    catalog(home.path(), &["../escape"]);
    assert!(discover_queues(home.path()).is_err());
}
