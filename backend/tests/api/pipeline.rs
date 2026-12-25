use super::{call, request};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn read_only_pipelines_and_sed() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.go"), "package main\n// TODO\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    let result = call(
        &app,
        "pipe",
        json!({"command":"rg -l TODO --glob '*.go' | head -1"}),
    )
    .await;
    assert_eq!(result["stdout"], "a.go\n");
    assert_eq!(result["exit_codes"], json!([0, 0]));
    let no_hits = call(&app, "pipe", json!({"command":"rg absent | wc -l"})).await;
    assert_eq!(no_hits["stdout"].as_str().unwrap().trim(), "0");
    assert_eq!(no_hits["exit_codes"], json!([1, 0]));

    let result = call(
        &app,
        "sed",
        json!({"path":"a.go","quiet":true,"script":"2p"}),
    )
    .await;
    assert_eq!(result["content"], "// TODO\n");
    for command in [
        "rg a > file",
        "rg --pre sh x",
        "rg a | sort -o file",
        "rg a | sed 's/a/b/w file'",
        "rg a | head /etc/passwd",
        "rg a; echo x",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            400,
        )
        .await;
    }
    request(
        &app,
        "/tools/call",
        json!({"name":"sed","args":{"path":"a.go","script":"1{w file}"}}),
        400,
    )
    .await;
    assert!(!root.path().join("file").exists());
}

#[tokio::test]
async fn chained_text_filters_accept_only_stdin() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("data"), "a:cat\nb:dog\nc:dog\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", dir.path().display())).unwrap();
    for (command, out) in [
        (
            "cat data | cut -d: -f2 | sort -u | tr a-z A-Z | paste -sd, -",
            "CAT,DOG\n",
        ),
        ("cat data | grep -i DOG | wc -l", "2\n"),
        (r#"cat data | grep -E "cat|dog" | head -1"#, "a:cat\n"),
        ("cat data | nl | tail -1", "     3\tc:dog\n"),
        (
            "cat data | cut -d: -f2 | uniq -c",
            "      1 cat\n      2 dog\n",
        ),
        ("cat data | sed -n '/dog/p'", "b:dog\nc:dog\n"),
    ] {
        let result = call(&app, "pipe", json!({"command":command})).await;
        let actual = result["stdout"].as_str().unwrap();
        // BSD and GNU utilities use different field widths for counts.
        if command.ends_with("uniq -c") || command.ends_with("wc -l") {
            let counts = |s: &str| {
                s.lines()
                    .map(str::trim_start)
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            assert_eq!(counts(actual), counts(out), "{command}");
        } else {
            assert_eq!(actual, out, "{command}");
        }
    }
    for command in [
        "cat data | cut -f1 /etc/passwd",
        "cat data | paste ../out",
        "cat data | uniq data out",
        "cat data | nl /etc/passwd",
        "cat data | grep x /etc/passwd",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            400,
        )
        .await;
    }
}

#[tokio::test]
async fn pipeline_expression_blocks_and_file_operands() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("input file"), "b 2\na 10\na 10\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    for (command, expected) in [
        (
            r"cat input\ file | sed '1,3{s/a/c/;}' | sort -r | uniq",
            "c 10\nb 2\n",
        ),
        ("sort -nr -k 2,2 'input file' | head -n1", "a 10\n"),
        (
            "sed -n -e '2,3{' -e 'y/a/A/' -e 'p' -e '}' 'input file'",
            "A 10\nA 10\n",
        ),
        ("grep -inw A 'input file' | cut -d: -f1", "2\n3\n"),
        ("rg --files -g '*file' | wc -l", "1\n"),
        (
            "cat 'input file' | tr -d ' ' | tail -n +2 | uniq -d",
            "a10\n",
        ),
        ("cat 'input file' | grep -o '[0-9]*' | sort -nu", "2\n10\n"),
    ] {
        let result = call(&app, "pipe", json!({"command":command})).await;
        assert_eq!(
            result["stdout"].as_str().unwrap().trim_start(),
            expected,
            "{command}"
        );
    }
    for script in [
        "{e id;}",
        "/x/{s/a/b/e;}",
        "/s/s/a/b/w out",
        "s;a;b;e",
        "1{1{e id}}",
        "{r secret;}",
        "{W out;}",
        "s/a/b/\ne id",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"sed","args":{"path":"input file","script":script}}),
            400,
        )
        .await;
    }
    for command in [
        "sort -roout",
        "sort --compress-program=id",
        "sort --files0-from=input",
        "sort --random-source=input",
        "rg -iz x",
        "sed -e '{' -e 'w out' -e '}'",
        "cat 'input file' | grep -f secret",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            400,
        )
        .await;
    }
    for command in [
        "rg --glob=/etc/* x",
        "rg -g../* x",
        "rg x ../outside",
        "cat /etc/passwd",
    ] {
        request(
            &app,
            "/tools/call",
            json!({"name":"pipe","args":{"command":command}}),
            403,
        )
        .await;
    }
    assert!(!root.path().join("out").exists());
    let result = call(
        &app,
        "sed",
        json!({"path":"input file","quiet":true,"script":r"/^b/,/^a/{s#\([0-9]\{1,\}\)#<\1>#p;}"}),
    )
    .await;
    assert_eq!(result["content"], "b <2>\na <10>\n");
}

#[tokio::test]
async fn common_search_flags_and_per_file_operands_work_like_a_shell() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(root.path().join("src/a.rs"), "needle\n").unwrap();
    fs::write(root.path().join("notes.txt"), "needle\nneedle\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let stdout = |result: serde_json::Value| result["stdout"].as_str().unwrap().to_owned();

    let included = call(
        &app,
        "pipe",
        json!({"command":"grep -rn --include=*.rs needle ."}),
    )
    .await;
    assert_eq!(
        stdout(included).trim_start_matches("./"),
        "src/a.rs:1:needle\n"
    );

    let vim = call(&app, "pipe", json!({"command":"rg --vimgrep needle src"})).await;
    assert_eq!(stdout(vim), "src/a.rs:1:1:needle\n");

    // Each file keeps its own line instead of being concatenated on stdin.
    let counts = stdout(call(&app, "pipe", json!({"command":"wc -l src/a.rs notes.txt"})).await);
    let rows: Vec<_> = counts
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .collect();
    assert_eq!(rows[0], ["1", "src/a.rs"]);
    assert_eq!(rows[1], ["2", "notes.txt"]);

    let error = request(
        &app,
        "/tools/call",
        json!({"name":"pipe","args":{"command":"grep --exec=x needle"}}),
        400,
    )
    .await;
    assert!(error["message"].as_str().unwrap().contains("--exec"));

    for script in [":a w out", "b end w out"] {
        request(
            &app,
            "/tools/call",
            json!({"name":"sed","args":{"path":"notes.txt","script":script}}),
            400,
        )
        .await;
    }
    request(
        &app,
        "/tools/call",
        json!({"name":"pipe","args":{"command":"uniq notes.txt out"}}),
        400,
    )
    .await;
    assert!(!root.path().join("out").exists());
}
