use super::{rank, Index, Repo};
use serde_json::{json, Value};
use std::fs;

fn repo(dir: &tempfile::TempDir, key: &str) -> Repo {
    Repo {
        key: key.into(),
        root: dir.path().canonicalize().unwrap(),
    }
}

/// Fuse `hits` with the lexical matches hybrid search would find.
fn fused(index: &Index, args: &Value, repos: &[Repo], limit: usize, hits: Vec<Value>) -> Value {
    let matches = index
        .matches(args, repos, super::lexical_limit(limit))
        .unwrap();

    index.fuse(args, repos, limit, hits, &matches).unwrap()
}

#[test]
fn reranking_uses_snapshot_identifiers_and_retains_similarity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lib.rs");
    fs::write(
        &path,
        "fn unrelated() {}\nfn parseHTTP42Response() { /* how do I find a */ }\nfn last() {}",
    )
    .unwrap();
    let index = Index::default().refresh(&[repo(&dir, "app")]).unwrap();
    fs::remove_file(path).unwrap();

    let chunks = &index.files.values().next().unwrap().chunks;
    let mut hits = vec![(0.9, &chunks[0]), (0.899, &chunks[1]), (0.1, &chunks[2])];
    for (query, expected) in [
        ("how do I find a", 0),
        ("absent", 0),
        ("http", 1),
        ("42", 1),
        ("parseHTTP42Response", 1),
    ] {
        let mut ranked = hits.clone();
        rank::reorder(&mut ranked, query);
        assert_eq!(ranked[0].1.id, hits[expected].1.id, "{query}");
        assert_eq!(ranked[0].0, hits[expected].0);
    }

    hits[1].0 = 0.11;
    rank::reorder(&mut hits, "http");
    assert_eq!(hits[0].1.symbol, "unrelated");
}

#[test]
fn overlapping_lines_boost_only_the_matching_sibling_and_keep_context() {
    let dir = tempfile::tempdir().unwrap();
    let padding = format!("    // {}\n", "λλ ".repeat(20)).repeat(44);
    fs::write(
        dir.path().join("lib.rs"),
        format!("fn first() {{}}\nfn second() {{\n{padding}    retry_now();\n    retry_now();\n}}"),
    )
    .unwrap();
    let repos = [repo(&dir, "app")];
    let index = Index::default().refresh(&repos).unwrap();
    let hits = index
        .files
        .values()
        .next()
        .unwrap()
        .chunks
        .iter()
        .map(|c| c.hit())
        .collect();
    let results = fused(
        &index,
        &json!({"query":"where is retry_now() implemented?"}),
        &repos,
        4,
        hits,
    );
    let top = &results[0];
    assert_eq!(top["hit"]["symbol"], "second");
    assert_eq!(top["grep_boost"], 2);
    assert_eq!(results[1]["grep_boost"], 0);
    assert_eq!(top["match_line"], 47);

    // The sibling inherits only part of the file's lexical score.
    let lexical = 1.01 / 61.0;
    let sibling = results[1]["final_score"].as_f64().unwrap();
    assert!((sibling - (1.0 / 61.0 + 0.3 * lexical)).abs() < 1e-10);

    assert_eq!(top["context_truncated"], true);
    let offset = 47 - top["context_start_line"].as_u64().unwrap();
    assert_eq!(
        top["context"]
            .as_str()
            .unwrap()
            .lines()
            .nth(offset as usize),
        Some("    retry_now();")
    );
}

#[test]
fn diversity_defers_repeated_files_but_fills_the_page() {
    let hits = (1..=6)
        .map(|id| json!({"repo":if id==6 {"other"} else {"app"}, "path":"lib.rs","id":id}))
        .collect();
    let page = fused(&Index::default(), &json!({"query":"what is"}), &[], 5, hits);
    let ids: Vec<_> = page
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["hit"]["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, [1, 2, 3, 6, 4]);
}

#[test]
fn lexical_retrieval_reserves_capacity_for_later_repositories() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    for i in 0..12 {
        fs::write(first.path().join(format!("z{i}.rs")), "fn lookup() {}").unwrap();
    }
    fs::write(second.path().join("z0.rs"), "fn lookup() {}").unwrap();
    let repos = [repo(&first, "z"), repo(&second, "a")];
    let index = Index::default().refresh(&repos).unwrap();
    let results = index
        .lexical(&json!({"query":"lookup","k":2}), &repos)
        .unwrap();
    assert_eq!(results[0]["hit"]["repo"], "a");
    assert_eq!(results[1]["hit"]["repo"], "z");
    assert_eq!(results[1]["hit"]["path"], "z0.rs");

    let scoped = index
        .lexical(&json!({"query":"lookup","repo":"a","kind":"class"}), &repos)
        .unwrap();
    assert_eq!(scoped, json!([]));
    let scoped = index
        .lexical(
            &json!({"query":"lookup","repo":"a","kind":"function"}),
            &repos,
        )
        .unwrap();
    assert_eq!(scoped.as_array().unwrap().len(), 1);
}

#[test]
fn lexical_ranking_distinguishes_source_tests_imports_and_literal_identifiers() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("tests")).unwrap();
    for (path, text) in [
        ("a.py", "from client import read_value"),
        ("b.py", "clientXread_value()"),
        ("c.py", "client.read_value_extra()"),
        ("tests/a.py", "client.read_value()"),
        ("z.py", "client.read_value()"),
    ] {
        fs::write(dir.path().join(path), text).unwrap();
    }

    let repos = [repo(&dir, "app")];
    let index = Index::default();
    let search = |query| index.lexical(&json!({"query":query}), &repos).unwrap();
    let normal = search("client.read_value()");
    assert_eq!(normal.as_array().unwrap().len(), 2);
    assert_eq!(normal[0]["hit"]["path"], "z.py");
    assert_eq!(
        search("tests client.read_value")[0]["hit"]["path"],
        "tests/a.py"
    );

    let method = json!({"id":1,"repo":"app","path":"a.py","start_line":3,"end_line":8});
    let ranked = |query| {
        fused(
            &index,
            &json!({"query":query}),
            &repos,
            8,
            vec![method.clone()],
        )
    };
    let normal = ranked("read_value");
    let same_file: Vec<_> = normal
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["hit"]["path"] == "a.py")
        .collect();
    assert_eq!(same_file.len(), 1);
    assert_eq!(same_file[0]["hit"], method);
    assert_eq!(ranked("import read_value")[0]["match_line"], 1);
}

#[test]
fn repeated_lines_share_one_file_boost_without_replacing_vector_results() {
    let dir = tempfile::tempdir().unwrap();
    let repos = [repo(&dir, "app")];
    fs::write(
        dir.path().join("implementation.rs"),
        "// obligation\n".repeat(20),
    )
    .unwrap();
    fs::write(dir.path().join("model.rs"), "// obligation").unwrap();
    let dense = [(1, "unrelated.rs"), (2, "implementation.rs")]
        .map(|(id, path)| json!({"id":id,"repo":"app","path":path,"start_line":50,"end_line":65}));
    let results = fused(
        &Index::default(),
        &json!({"query":"obligation"}),
        &repos,
        4,
        dense.into(),
    );
    let page = results.as_array().unwrap();
    assert_eq!(page.len(), 4);
    assert_eq!(page[0]["hit"]["path"], "implementation.rs");
    assert_eq!(page.iter().filter(|v| v["hit"]["id"] == 0).count(), 2);
    assert!(page.iter().any(|v| v["hit"]["path"] == "model.rs"));
}

#[test]
fn lexical_candidates_prefer_tests_whatever_the_query_case_and_kinds_ignore_case() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("tests")).unwrap();
    fs::write(dir.path().join("lib.rs"), "fn parse_foo() {}").unwrap();
    fs::write(
        dir.path().join("tests/foo.rs"),
        "fn check_parse_foo() { parse_foo(); }",
    )
    .unwrap();
    let repos = [repo(&dir, "app")];
    let index = Index::default().refresh(&repos).unwrap();

    let found = index
        .matches(&json!({"query": "Tests for parse_foo"}), &repos, 8)
        .unwrap();
    assert_eq!(found[0]["path"], "tests/foo.rs");

    for (kind, count) in [
        ("Function", 2),
        ("FUNCTION", 2),
        ("no-such-kind", 2),
        ("class", 0),
    ] {
        let found = index
            .matches(&json!({"query": "parse_foo", "kind": kind}), &repos, 8)
            .unwrap();
        assert_eq!(found.len(), count, "{kind}");
    }
}

#[test]
fn an_unknown_repository_is_reported_instead_of_returning_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let repos = [repo(&dir, "app")];
    let index = Index::default().refresh(&repos).unwrap();

    let error = index
        .lexical(&json!({"query": "x", "repo": "typo"}), &repos)
        .unwrap_err();
    assert!(error.message().contains("available: app"), "{error}");
}

#[test]
fn hybrid_text_uses_the_owning_root_before_and_after_indexing() {
    let outer = tempfile::tempdir().unwrap();
    let inner = tempfile::Builder::new()
        .prefix("lib")
        .tempdir_in(outer.path())
        .unwrap();
    let other = tempfile::tempdir().unwrap();
    let roots = [
        repo(&outer, "app"),
        repo(&inner, "lib"),
        repo(&other, "other"),
    ];

    for root in &roots {
        fs::write(root.root.join("main.rs"), "fn needle() {}").unwrap();
    }

    for index in [Index::default(), Index::default().refresh(&roots).unwrap()] {
        for (scope, expected) in [
            ("", vec!["app", "lib", "other"]),
            ("app", vec!["app", "lib"]),
            ("lib", vec!["lib"]),
        ] {
            let hits = index
                .lexical(&json!({"query":"needle","repo":scope}), &roots)
                .unwrap();
            let mut owners = Vec::new();

            for result in hits.as_array().unwrap() {
                assert_eq!(result["hit"]["path"], "main.rs");
                owners.push(result["hit"]["repo"].as_str().unwrap());
            }

            owners.sort();
            assert_eq!(owners, expected);
        }
    }
}
