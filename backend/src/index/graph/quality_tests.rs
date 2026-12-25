use super::Builder;
use crate::index::Index;
use crate::workspace::Repo;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[test]
fn resolve_legacy_graph_fixtures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/graph_quality");
    let mut failures = vec![];
    for line in fs::read_to_string(root.join("cases.txt")).unwrap().lines() {
        let mut cols = line.split_whitespace();
        let name = cols.next().unwrap();
        let allowed: usize = cols.next().unwrap().parse().unwrap();
        let extra: usize = cols.next().unwrap_or("0").parse().unwrap();
        let repo = Repo {
            key: "fixture".into(),
            root: root.join(name),
        };
        let repos = std::slice::from_ref(&repo);
        let index = Index::default().refresh(repos).unwrap();
        let mut graph = Builder::new(
            index
                .files
                .values()
                .flat_map(|f| f.chunks.iter().chain(f.file.iter()))
                .collect(),
        );
        graph.link_imports(&index, repos);
        let mut missing = 0;
        let mut wrong = 0;
        for row in fs::read_to_string(repo.root.join("expected.tsv"))
            .unwrap()
            .lines()
        {
            let fields: Vec<_> = row.split('\t').collect();
            let line: usize = fields[2].parse().unwrap();
            let mut got: HashSet<_> = graph
                .edges
                .iter()
                .filter(|e| {
                    e.kind == fields[0] && e.line == line && e.src.path == Path::new(fields[1])
                })
                .map(|e| (e.dst.path.as_path(), e.dst.start_line))
                .collect();
            let found =
                fields[3] == "-" || got.remove(&(Path::new(fields[3]), fields[4].parse().unwrap()));
            missing += usize::from(!found);
            wrong += got.len();
            if !found || !got.is_empty() {
                eprintln!("{name} {row} extra {got:?}");
            }
        }
        if missing > allowed || wrong > extra {
            failures.push(name.to_string())
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn unchanged_importer_follows_replaced_module_and_alias() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let repos = [Repo {
        key: "app".into(),
        root: root.clone(),
    }];
    let caller = root.join("app.ts");
    let body = "export function save() {}";
    fs::write(
        &caller,
        "import { save } from './util';\nexport function run() { save(); }",
    )
    .unwrap();
    fs::write(root.join("util.ts"), body).unwrap();
    fs::write(root.join("decoy.ts"), body).unwrap();

    let target = |index: &Index| {
        let args = serde_json::json!({"name":"run","direction":"out"});
        let edges = index.graph("trace_path", &args, &repos).unwrap();
        assert_eq!(edges.as_array().unwrap().len(), 1, "{edges}");
        edges[0]["dst_path"].clone()
    };
    let index = Index::default().refresh(&repos).unwrap();
    assert_eq!(target(&index), "util.ts");

    fs::remove_file(root.join("util.ts")).unwrap();
    fs::create_dir(root.join("util")).unwrap();
    fs::write(root.join("util/index.ts"), body).unwrap();
    let next = index.refresh(&repos).unwrap();
    assert_eq!(target(&next), "util/index.ts");

    fs::write(
        &caller,
        "import { save as persist } from './util/index.js';\nexport function run() { persist(); }",
    )
    .unwrap();
    assert_eq!(target(&next.refresh(&repos).unwrap()), "util/index.ts");
}
