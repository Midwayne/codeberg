use super::Graph;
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
        let mut graph = Graph::new(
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
