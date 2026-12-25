use super::{call, request, send};
use codeberg_d::{catalog, startup};
use serde_json::{json, Value};
use std::fs;

#[tokio::test]
async fn rename_preserves_identity_and_survives_restart() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = catalog(home.path(), None).unwrap();
    let mut project = request(&app, "/projects", json!({"root":root.path()}), 201).await;
    let url = format!("/projects/{}", project["id"].as_str().unwrap());
    let name = "λ".repeat(120);
    let renamed = send(
        &app,
        "PATCH",
        &url,
        json!({"name":format!(" {name} ")}),
        200,
    )
    .await;
    project["name"] = json!(name);
    assert_eq!(renamed, project);

    for invalid in ["   ".to_string(), format!("{name}x")] {
        send(&app, "PATCH", &url, json!({"name":invalid}), 400).await;
    }
    drop(app);
    let app = catalog(home.path(), None).unwrap();
    let saved = request(&app, "/projects", Value::Null, 200).await;
    assert_eq!(saved["defaultId"], project["id"]);
    assert_eq!(saved["projects"][0], project);
}

#[tokio::test]
async fn failed_mutations_keep_the_catalog_route_and_history() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = catalog(home.path(), None).unwrap();
    let added = request(&app, "/projects", json!({"root":root.path()}), 201).await;
    let id = added["id"].as_str().unwrap();
    let url = format!("/projects/{id}");
    let dir = home.path().join("projects").join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("history"), "chat").unwrap();
    let before = request(&app, "/projects", Value::Null, 200).await;
    let repos = call(&app, "repos", json!({})).await;

    // Fail atomic replacement even when running with elevated permissions.
    let file = home.path().join("projects.json");
    let backup = home.path().join("backup");
    fs::rename(&file, &backup).unwrap();
    fs::create_dir(&file).unwrap();
    send(&app, "PATCH", &url, json!({"name":"changed"}), 500).await;
    send(&app, "DELETE", &url, json!({"mode":"all"}), 500).await;
    assert_eq!(request(&app, "/projects", Value::Null, 200).await, before);
    assert_eq!(call(&app, "repos", json!({})).await, repos);
    fs::remove_dir(&file).unwrap();
    fs::rename(backup, file).unwrap();

    // Fail cleanup after the catalog write and verify durable rollback.
    fs::write(dir.join("index"), "not a directory").unwrap();
    send(&app, "DELETE", &url, json!({"mode":"index"}), 500).await;
    drop(app);
    let app = catalog(home.path(), None).unwrap();
    assert_eq!(request(&app, "/projects", Value::Null, 200).await, before);
    assert_eq!(call(&app, "repos", json!({})).await, repos);
    assert_eq!(fs::read_to_string(dir.join("history")).unwrap(), "chat");
}

#[tokio::test]
async fn deleting_startup_project_switches_default_until_explicit_readd() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let config = format!("app\t{}", root.path().display());
    let app = startup(home.path(), &config, None).unwrap();
    let first = request(&app, "/projects", Value::Null, 200).await;
    let id = first["defaultId"].as_str().unwrap();
    let second = request(&app, "/projects", json!({"root":other.path()}), 201).await;
    let url = format!("/projects/{id}");
    send(&app, "DELETE", &url, json!({"mode":"unknown"}), 400).await;
    send(&app, "DELETE", &url, json!({"mode":"index"}), 200).await;
    drop(app);

    let app = startup(home.path(), &config, None).unwrap();
    assert_eq!(call(&app, "repos", json!({})).await, second["roots"]);
    request(&app, &format!("{url}/health"), Value::Null, 404).await;
    let added = request(&app, "/projects", json!({"root":root.path()}), 201).await;
    assert_eq!(added["id"], id);
    drop(app);
    let app = startup(home.path(), &config, None).unwrap();
    assert_eq!(
        request(&app, "/projects", Value::Null, 200).await["defaultId"],
        id
    );
}

#[tokio::test]
async fn discovery_stops_at_markers_and_disambiguates_siblings() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    for marker in [
        "a/lib/.git",
        "a/lib/sub/go.mod",
        "b/lib/package.json",
        ".hidden/Cargo.toml",
        "vendor/go.mod",
    ] {
        let path = root.path().join(marker);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }

    let app = catalog(home.path(), None).unwrap();
    let project = request(&app, "/projects", json!({"root":root.path()}), 201).await;
    let roots = project["roots"].as_array().unwrap();
    assert_eq!(roots.len(), 3);
    assert_ne!(roots[1]["key"], roots[2]["key"]);
    let sub = request(
        &app,
        "/projects",
        json!({"root":root.path().join("a/lib")}),
        201,
    )
    .await;
    assert_eq!(sub["roots"].as_array().unwrap().len(), 1);
    assert_eq!(sub["roots"][0]["root"], roots[1]["root"]);
    drop(app);

    let offline = root.path().join("a");
    fs::rename(&offline, root.path().join("moved")).unwrap();
    let app = catalog(home.path(), None).unwrap();
    let projects = request(&app, "/projects", Value::Null, 200).await;
    assert_eq!(projects["projects"][1], sub);
}

#[cfg(unix)]
#[tokio::test]
async fn deleting_a_symlinked_project_directory_never_follows_it() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = catalog(home.path(), None).unwrap();
    let project = request(&app, "/projects", json!({"root":root.path()}), 201).await;
    let id = project["id"].as_str().unwrap();
    let projects = home.path().join("projects");
    fs::create_dir_all(&projects).unwrap();
    std::os::unix::fs::symlink(root.path(), projects.join(id)).unwrap();
    fs::create_dir(root.path().join("index")).unwrap();
    fs::write(root.path().join("index/source"), "original").unwrap();

    send(
        &app,
        "DELETE",
        &format!("/projects/{id}"),
        json!({"mode":"index"}),
        403,
    )
    .await;
    assert_eq!(
        fs::read_to_string(root.path().join("index/source")).unwrap(),
        "original"
    );
    assert_eq!(
        request(&app, "/projects", Value::Null, 200).await["defaultId"],
        id
    );
}

#[tokio::test]
async fn a_missing_startup_root_is_skipped_and_old_single_root_projects_are_split() {
    let home = tempfile::tempdir().unwrap();
    let live = tempfile::tempdir().unwrap();
    let old = tempfile::tempdir().unwrap();
    fs::create_dir_all(old.path().join("svc/.git")).unwrap();
    let old_root = old.path().canonicalize().unwrap();

    // A project saved before discovery existed: one root, no directory.
    let saved = json!({
        "version": 1,
        "defaultId": "p-0123456789abcdef",
        "legacyId": "",
        "projects": [{
            "id": "p-0123456789abcdef",
            "name": "old",
            "roots": [{"key": "mine", "root": old_root}],
        }],
    });
    fs::write(home.path().join("projects.json"), saved.to_string()).unwrap();

    let roots = format!(
        "live\t{}\ngone\t{}",
        live.path().display(),
        live.path().join("missing").display()
    );
    let app = startup(home.path(), &roots, None).unwrap();

    let catalog = request(&app, "/projects", Value::Null, 200).await;
    let old = &catalog["projects"][0];
    assert_eq!(old["roots"][0]["key"], "mine");
    assert_eq!(old["roots"][1]["key"], "svc");

    let started = call(&app, "repos", json!({})).await;
    assert_eq!(started.as_array().unwrap().len(), 1);
    assert_eq!(started[0]["key"], "live");
}
