use super::subscribe::relevant;
use super::Changes;
use crate::index::refresh::ignored;
use crate::workspace::Repo;
use notify::event::{ModifyKind, RemoveKind, RenameMode};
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

#[test]
fn a_held_snapshot_does_not_block_publishing_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let repos = [Repo {
        key: "app".into(),
        root: dir.path().canonicalize().unwrap(),
    }];
    let live = super::LiveIndex::new(&repos, None, None).unwrap();

    let _held = live.snapshot();

    assert!(live.snapshot.try_write().is_ok());
}

#[test]
fn watcher_events_keep_only_paths_indexing_could_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    let repos = [Repo {
        key: "app".into(),
        root: root.clone(),
    }];
    let event = |paths: &[&str]| {
        let mut event = Event::new(EventKind::Any);
        for path in paths {
            event = event.add_path(root.join(path));
        }
        Ok(event)
    };

    let kept = relevant(event(&["src/lib.rs", "out/lib.o", "src", "gone"]), &repos);
    let paths = kept.unwrap().unwrap().paths;
    assert_eq!(
        paths,
        [root.join("src/lib.rs"), root.join("src"), root.join("gone")]
    );

    assert!(relevant(event(&["build.log", "target/debug/app.rs"]), &repos).is_none());
    assert!(relevant(Ok(Event::new(EventKind::Any)), &repos).is_some());
}

#[test]
fn a_burst_of_writes_settles_once_it_goes_quiet() {
    let (signal, events) = std::sync::mpsc::sync_channel(1);
    let started = std::time::Instant::now();

    let writer = std::thread::spawn(move || {
        for _ in 0..8 {
            let _ = signal.try_send(());
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        signal
    });

    assert!(super::update::settle(&events));
    let waited = started.elapsed();
    assert!(
        waited >= std::time::Duration::from_millis(300),
        "{waited:?}"
    );
    assert!(waited < std::time::Duration::from_secs(2), "{waited:?}");

    drop(writer.join().unwrap());
    assert!(!super::update::settle(&events));
}

#[test]
fn removed_or_renamed_dotted_directories_drop_their_indexed_descendants() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let repos = [Repo {
        key: "app".into(),
        root: root.clone(),
    }];
    let old = root.join("api.v2");
    std::fs::create_dir(&old).unwrap();
    std::fs::write(old.join("lib.rs"), "fn gone() {}").unwrap();
    let original = crate::index::Index::default().refresh(&repos).unwrap();
    assert_eq!(original.chunks().count(), 1);
    std::fs::remove_dir_all(&old).unwrap();

    for kind in [
        EventKind::Remove(RemoveKind::Folder),
        EventKind::Remove(RemoveKind::Any),
        EventKind::Modify(ModifyKind::Name(RenameMode::From)),
    ] {
        let mut changes = Changes::default();
        let event = Event::new(kind).add_path(old.clone());
        if let Some(event) = relevant(Ok(event), &repos) {
            changes.record(event);
        }

        let next = original.scan(&repos, &changes).unwrap();
        assert_eq!(next.chunks().count(), 0, "{kind:?}");
    }

    let log = Event::new(EventKind::Remove(RemoveKind::File)).add_path(root.join("build.log"));
    assert!(relevant(Ok(log), &repos).is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn a_missing_root_requires_the_short_fallback_interval() {
    let dir = tempfile::tempdir().unwrap();
    let repos = [Repo {
        key: "missing".into(),
        root: dir.path().join("missing"),
    }];

    let watch = super::subscribe::Watch::start(&repos, |_| {});
    assert!(!watch.active());

    std::fs::create_dir(&repos[0].root).unwrap();
    watch.recheck(&repos);
    assert!(watch.active());
}
