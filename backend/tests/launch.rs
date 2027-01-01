use std::fs;
use std::process::Command;
use std::time::Duration;

#[test]
fn opt_in_pull_updates_a_local_clone() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .current_dir(root)
            .args(args)
            .status()
            .unwrap()
            .success());
    };
    git(&["init", "-q"]);
    let commit = || {
        git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-qam",
            "change",
        ])
    };
    fs::write(root.join("file"), "one").unwrap();
    git(&["add", "file"]);
    commit();
    git(&["clone", "-q", ".", "mirror"]);
    fs::write(root.join("file"), "two").unwrap();
    commit();

    let mut daemon = Command::new(env!("CARGO_BIN_EXE_codeberg-d"))
        .env(
            "CODEBERG_ROOTS",
            format!("test\t{}", root.join("mirror").display()),
        )
        .env("CODEBERG_HOME", root.join("home"))
        .env("CODEBERG_HTTP_PORT", "0")
        .env("CODEBERG_GIT_PULL_INTERVAL_SEC", "1")
        .env_remove("CODEBERG_GIT_DIR")
        .env("CBERG_MODEL", "unused")
        .env("CODEBERG_VECTOR", "OFF")
        .spawn()
        .unwrap();
    let updated = (0..50).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        fs::read_to_string(root.join("mirror/file")).is_ok_and(|s| s == "two")
    });
    let _ = daemon.kill();
    daemon.wait().unwrap();
    assert!(updated);
}

#[test]
fn capability_probe_does_not_start_a_server_or_claim_a_missing_runtime() {
    let result = Command::new(env!("CARGO_BIN_EXE_codeberg-d"))
        .arg("--capabilities")
        .env("CODEBERG_HTTP_PORT", "invalid")
        .env("ORT_DYLIB_PATH", "/nonexistent/libonnxruntime.so")
        .output()
        .unwrap();
    assert!(result.status.success());
    let caps: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(caps["onnx"], false);
    assert_eq!(caps["backend"], "rust");
    assert_eq!(caps["web_standalone"], 1);
    assert!(caps.get("agent_worker").is_none());
    assert!(caps.get("web_socket").is_none());
}

#[test]
fn export_chunks_for_training_without_a_model() {
    let repo = tempfile::tempdir().unwrap();
    fs::write(repo.path().join("a.py"), "def add(x):\n    return x + 1\n").unwrap();
    let limited = Command::new(env!("CARGO_BIN_EXE_codeberg-d"))
        .args(["--export-chunks", "app"])
        .arg(repo.path())
        .env("CBERG_MAX_FILE_BYTES", "10")
        .output()
        .unwrap();
    assert!(limited.status.success() && limited.stdout.is_empty());
    let result = Command::new(env!("CARGO_BIN_EXE_codeberg-d"))
        .args(["--export-chunks", "app"])
        .arg(repo.path())
        .env("CODEBERG_HTTP_PORT", "invalid")
        .output()
        .unwrap();
    assert!(result.status.success());
    let chunk: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(
        chunk,
        serde_json::json!({"id":"app:a.py:1:add","repo":"app","path":"a.py","kind":"function","symbol":"add","line":1,"end_line":2,"text":"def add(x):\n    return x + 1"})
    );
}
