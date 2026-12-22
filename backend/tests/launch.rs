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
