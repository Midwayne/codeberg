use super::Changes;
use crate::index::refresh::ignored;
use crate::workspace::Repo;
use notify::{Event, EventKind};
use std::path::Path;

#[test]
fn directory_events_cover_descendants_until_an_unscoped_event_invalidates_everything() {
    let mut changes = Changes::default();
    let event = Event::new(EventKind::Any).add_path("src".into());
    changes.record(Ok(event));

    assert!(changes.includes(Path::new("src/nested/lib.rs")));
    assert!(!changes.includes(Path::new("src2/lib.rs")));
    assert!(!changes.everything_changed());

    changes.record(Ok(Event::new(EventKind::Any)));
    assert!(changes.includes(Path::new("src2/lib.rs")));
    assert!(changes.everything_changed());
}

#[test]
fn skip_listed_directories_are_ignored_but_files_with_those_names_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
    std::fs::write(root.join("build"), "").unwrap();
    let repos = [Repo {
        key: "app".into(),
        root: root.clone(),
    }];

    assert!(ignored(&repos, &root.join("node_modules")));
    assert!(ignored(&repos, &root.join("node_modules/pkg/index.js")));
    assert!(ignored(&repos, &root.join(".git/index")));
    assert!(!ignored(&repos, &root.join("build")));
    assert!(!ignored(&repos, &root.join("src/lib.rs")));
}
