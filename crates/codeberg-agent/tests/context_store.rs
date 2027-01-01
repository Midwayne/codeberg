use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;

use codeberg_agent::context::{
    grep_context, is_spill_preview, present_tool_output, publish_skills, read_context,
    spill_if_large, spill_result_count, tail_context, ContextStore, GrepInput, MAX_INLINE_SKILLS,
    MAX_REGEX_GROUP_DEPTH, SPILL_CHARS,
};
use codeberg_agent::prompts::SkillSummary;
use serde_json::json;
use tempfile::tempdir;

#[tokio::test]
async fn spill_writes_large_output_once_and_deduplicates_index() {
    let dir = tempdir().unwrap();
    let store = ContextStore::open(dir.path().join("ctx")).unwrap();

    assert!(spill_if_large(&store, "grep", "short", None, None)
        .await
        .unwrap()
        .is_none());

    let large = format!(
        "HEAD-MARKER\n{}\nTAIL-MARKER",
        "x".repeat(SPILL_CHARS + 200)
    );
    let preview = spill_if_large(&store, "grep", &large, None, Some(12))
        .await
        .unwrap()
        .expect("large output should spill");

    assert!(is_spill_preview(&preview));
    assert_eq!(spill_result_count(&preview), Some(12));
    assert!(preview.contains("HEAD-MARKER"));
    assert!(preview.contains("TAIL-MARKER"));

    // Already-spilled preview must not re-spill.
    assert!(spill_if_large(&store, "grep", &preview, None, None)
        .await
        .unwrap()
        .is_none());

    // Spilling identical body again must not duplicate INDEX.txt.
    let _ = spill_if_large(&store, "grep", &large, None, Some(12))
        .await
        .unwrap();
    let index = fs::read_to_string(store.root().join("tools/INDEX.txt")).unwrap();
    assert_eq!(index.lines().count(), 1);
}

#[tokio::test]
async fn present_tool_output_logs_terminal_tools_and_checks_compact_json_size() {
    let dir = tempdir().unwrap();
    let store = ContextStore::open(dir.path().join("ctx")).unwrap();
    let payload = json!({ "items": vec!["a"; 10] });

    let shown = present_tool_output(
        &store,
        "bash",
        &json!({ "cmd": "ls" }),
        payload.clone(),
        Some(500),
    )
    .await
    .unwrap();
    assert_eq!(shown, payload);

    let log_path = store.root().join("terminals/bash.log");
    let log = fs::read_to_string(log_path).unwrap();
    assert!(log.contains("===== "));
    assert!(log.contains("bash"));

    let big_arr = json!(vec!["item-value-12345"; 80]);
    let spilled = present_tool_output(&store, "search", &json!({}), big_arr, Some(200))
        .await
        .unwrap();
    let text = spilled
        .as_str()
        .expect("array should spill to preview string");
    assert_eq!(spill_result_count(text), Some(80));
}

#[tokio::test]
async fn read_grep_tail_handle_paging_regex_and_limits() {
    let dir = tempdir().unwrap();
    let store = ContextStore::open(dir.path().join("ctx")).unwrap();
    let lines: Vec<String> = (1..=30)
        .map(|n| format!("line-{n:02} alpha beta"))
        .collect();
    let path = store
        .write_rel("notes/sample.txt", &lines.join("\n"))
        .await
        .unwrap();

    // Directory listing appends trailing slash to subdirectories.
    let listing = read_context(&store, ".", None, None, None);
    assert_eq!(listing, "notes/");

    let page = read_context(&store, "notes/sample.txt", Some(3), Some(5), None);
    assert_eq!(
        page,
        "3|line-03 alpha beta\n4|line-04 alpha beta\n5|line-05 alpha beta\n[More text: use context_read with next_start_line=6; next_start_column=1 as start_line/start_column.]"
    );

    let past_eof = read_context(&store, "notes/sample.txt", Some(99), None, None);
    assert_eq!(past_eof, "error: requested position is past end of file");

    let tail = tail_context(&store, &path.to_string_lossy(), Some(3));
    assert_eq!(
        tail,
        "28|line-28 alpha beta\n29|line-29 alpha beta\n30|line-30 alpha beta"
    );

    // Literal and regex grep.
    let literal_hit = grep_context(
        &store,
        &GrepInput {
            pattern: "line-15".into(),
            path: Some("notes".into()),
            literal: Some(true),
            limit: None,
        },
    );
    assert!(literal_hit.contains(":15:line-15 alpha beta"));

    let regex_hit = grep_context(
        &store,
        &GrepInput {
            pattern: r"line-(01|02)".into(),
            path: None,
            literal: Some(false),
            limit: Some(1),
        },
    );
    assert!(regex_hit.contains(":1:line-01 alpha beta"));
    assert!(regex_hit.contains("[Match limit reached"));

    // Reject multiline literal and deeply nested regex groups.
    let multiline = grep_context(
        &store,
        &GrepInput {
            pattern: "a\nb".into(),
            literal: Some(true),
            ..Default::default()
        },
    );
    assert!(multiline.starts_with("error:"));

    let deep = format!(
        "{}x{}",
        "(".repeat(MAX_REGEX_GROUP_DEPTH + 1),
        ")".repeat(MAX_REGEX_GROUP_DEPTH + 1)
    );
    let deep_err = grep_context(
        &store,
        &GrepInput {
            pattern: deep,
            literal: Some(false),
            ..Default::default()
        },
    );
    assert!(deep_err.contains("nested groups"));
}

#[tokio::test]
async fn rejects_traversal_sibling_prefixes_symlinks_and_binary_files() {
    let dir = tempdir().unwrap();
    let ctx_root = dir.path().join("ctx");
    let sibling = dir.path().join("ctx2");
    let extra = dir.path().join("skills");

    fs::create_dir_all(&sibling).unwrap();
    fs::create_dir_all(&extra).unwrap();

    let secret = sibling.join("secret.txt");
    fs::write(&secret, "top-secret").unwrap();
    let skill = extra.join("SKILL.md");
    fs::write(&skill, "skill-body").unwrap();

    let store = ContextStore::open(&ctx_root).unwrap();

    // Parent traversal and sibling prefix bypass attempts.
    assert!(store.resolve("../ctx2/secret.txt").is_none());
    assert!(store.resolve(&secret.to_string_lossy()).is_none());
    assert!(store.resolve("notes\0evil").is_none());
    assert!(store.write_rel("../ctx2/pwn.txt", "nope").await.is_err());
    assert!(store.write_rel("/tmp/pwn.txt", "nope").await.is_err());

    #[cfg(unix)]
    {
        // Symlink inside context root pointing outside must be denied for both reads and writes.
        let link = ctx_root.join("escape.txt");
        symlink(&secret, &link).unwrap();
        assert!(store.resolve("escape.txt").is_none());
        assert!(read_context(&store, "escape.txt", None, None, None).starts_with("error:"));
        assert!(store.write_rel("escape.txt", "overwrite").await.is_err());
        assert_eq!(fs::read_to_string(&secret).unwrap(), "top-secret");

        // Symlinked subdirectory pointing outside must also be denied on write.
        let dir_link = ctx_root.join("outside_dir");
        symlink(&sibling, &dir_link).unwrap();
        assert!(store
            .write_rel("outside_dir/new.txt", "nope")
            .await
            .is_err());
    }

    // Explicit allow permits reading skill root.
    store.allow(&extra);
    assert_eq!(
        read_context(&store, &skill.to_string_lossy(), None, None, None),
        "1|skill-body"
    );

    // Binary file containing NUL byte is rejected cleanly.
    let bin = ctx_root.join("blob.bin");
    fs::write(&bin, b"abc\0def").unwrap();
    assert_eq!(
        read_context(&store, "blob.bin", None, None, None),
        "error: file is unreadable or too large"
    );
}

#[tokio::test]
async fn rejects_nested_symlink_dir_creation_internal_write_symlinks_and_handles_empty_dir_grep() {
    let dir = tempdir().unwrap();
    let ctx_root = dir.path().join("ctx");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();

    let store = ContextStore::open(&ctx_root).unwrap();

    // Empty allowed directory returns "no matches", not path-not-found error.
    let empty_dir = ctx_root.join("empty_sub");
    fs::create_dir_all(&empty_dir).unwrap();
    let empty_res = grep_context(
        &store,
        &GrepInput {
            pattern: "anything".into(),
            path: Some("empty_sub".into()),
            literal: Some(true),
            limit: None,
        },
    );
    assert_eq!(empty_res, "no matches");

    #[cfg(unix)]
    {
        // Symlinked directory must NOT allow create_dir inside outside target.
        let ext_link = ctx_root.join("ext_link");
        symlink(&outside, &ext_link).unwrap();
        assert!(store
            .write_rel("ext_link/nested/escape.txt", "pwn")
            .await
            .is_err());
        assert!(!outside.join("nested").exists());

        // Even an internal symlink pointing inside ctx_root must be rejected on write.
        let internal = store.write_rel("real.txt", "original").await.unwrap();
        let internal_link = ctx_root.join("inner_link.txt");
        symlink(&internal, &internal_link).unwrap();
        assert!(store
            .write_rel("inner_link.txt", "overwritten")
            .await
            .is_err());
        assert_eq!(fs::read_to_string(&internal).unwrap(), "original");

        // grep_context skips symlinks inside the tree rather than following them.
        let grep_hits = grep_context(
            &store,
            &GrepInput {
                pattern: "original".into(),
                path: Some(".".into()),
                literal: Some(true),
                limit: None,
            },
        );
        assert_eq!(grep_hits.lines().count(), 1);
        assert!(grep_hits.contains("real.txt"));
        assert!(!grep_hits.contains("inner_link.txt"));
    }
}

#[tokio::test]
async fn publish_skills_allows_directories_and_writes_index_only_when_exceeding_30() {
    let dir = tempdir().unwrap();
    let store = ContextStore::open(dir.path().join("ctx")).unwrap();

    let mut skills = Vec::new();
    for i in 0..=MAX_INLINE_SKILLS {
        let skill_dir = dir.path().join(format!("skill-{i:02}"));
        fs::create_dir_all(&skill_dir).unwrap();
        let skill_file = skill_dir.join("SKILL.md");
        fs::write(&skill_file, format!("# Skill {i}\ninstructions")).unwrap();
        skills.push(SkillSummary {
            name: format!("skill-{i:02}"),
            description: format!("Description {i}"),
            file: skill_file.to_string_lossy().into_owned(),
        });
    }

    // 31 skills (> 30): allows all dirs and creates skills/INDEX.md.
    publish_skills(&store, &skills).await.unwrap();
    let index_content = read_context(&store, "skills/INDEX.md", Some(1), Some(200), None);
    assert!(index_content.contains("skill-00"));
    assert!(index_content.contains("skill-30"));
    assert!(read_context(&store, &skills[30].file, None, None, None).contains("# Skill 30"));

    // <= 30 skills: removes stale skills/INDEX.md while still allowing skill directories.
    publish_skills(&store, &skills[..2]).await.unwrap();
    assert!(!store.root().join("skills/INDEX.md").exists());
    assert!(read_context(&store, &skills[0].file, None, None, None).contains("# Skill 0"));
}
