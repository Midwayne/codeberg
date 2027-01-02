use super::{is_pid_alive, is_safe_segment, non_unix};
#[cfg(unix)]
use super::{is_symlink_error, open_dir_nofollow, write_atomic};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use tempfile::tempdir;

#[test]
fn validates_safe_path_segments() {
    assert!(is_safe_segment("queue.json"));
    assert!(is_safe_segment("chat-123_abc"));

    for bad in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
        assert!(!is_safe_segment(bad), "expected {bad:?} to be rejected");
    }
}

#[test]
fn non_unix_helpers_support_atomic_io_locking_and_pid_checks() {
    let root = tempdir().unwrap();
    let dir_path = root.path().join("store");

    non_unix::create_dir_private(&dir_path).unwrap();
    let root_dir = non_unix::open_root_dir(&dir_path).unwrap();
    let ensured = non_unix::ensure_dir_nofollow(&dir_path).unwrap();
    let sub = non_unix::ensure_subdir_nofollow(&ensured, "sub").unwrap();
    let opened_sub = non_unix::open_subdir_nofollow(&root_dir, "sub").unwrap();

    let sub_path = dir_path.join("sub");
    let v1 = non_unix::write_atomic(&sub, &sub_path, "item.json", br#"{"ok":1}"#).unwrap();
    let v2 = non_unix::metadata_version(&fs::metadata(sub_path.join("item.json")).unwrap());
    assert_eq!(v1, v2);

    let mut reader = non_unix::open_regular_nofollow(&opened_sub, "item.json").unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut reader, &mut text).unwrap();
    assert_eq!(text, r#"{"ok":1}"#);

    let mut appender = non_unix::open_file_append_nofollow(&sub, "events.jsonl").unwrap();
    appender.write_all(b"line1\n").unwrap();
    drop(appender);

    let rw = non_unix::open_file_rw_nofollow(&sub, "events.jsonl").unwrap();
    rw.set_len(0).unwrap();
    drop(rw);

    let direct = non_unix::create_private_file(&dir_path.join("direct.txt")).unwrap();
    drop(direct);
    let _ = non_unix::open_file_nofollow(&dir_path.join("direct.txt")).unwrap();

    let meta = non_unix::entry_meta_nofollow(&sub, "item.json")
        .unwrap()
        .unwrap();
    assert!(meta.is_regular);
    assert!(!meta.is_symlink);

    let removed = non_unix::unlink_nofollow(&sub, "item.json")
        .unwrap()
        .unwrap();
    assert_eq!(removed.size, meta.size);
    assert!(non_unix::entry_meta_nofollow(&sub, "item.json")
        .unwrap()
        .is_none());

    let (_locked_dir, lock) = non_unix::lock_dir(&dir_path).unwrap();
    assert!(dir_path.join(".codeberg-dir.lock").is_file());
    assert!(non_unix::try_lock_dir(&dir_path).is_err());
    drop(lock);

    let (_relocked, lock2) = non_unix::try_lock_dir(&dir_path).unwrap();
    drop(lock2);

    assert!(non_unix::is_pid_alive(std::process::id()));
    assert!(!non_unix::is_pid_alive(0));
    assert!(is_pid_alive(std::process::id()));
    assert!(!is_pid_alive(0));
}

#[test]
fn non_unix_uri_encoding_handles_windows_paths() {
    let encoded =
        non_unix::encode_path_for_uri(Path::new(r"\\?\C:\Users\me\my chats\sessions.sqlite"));
    assert_eq!(encoded, "/C:/Users/me/my%20chats/sessions.sqlite");
}

#[test]
fn non_unix_write_atomic_uses_canonical_dir_path_and_classifies_transient_errors() {
    let root = tempdir().unwrap();
    let real_dir = root.path().join("real");
    let decoy_dir = root.path().join("decoy");
    fs::create_dir_all(&real_dir).unwrap();
    fs::create_dir_all(&decoy_dir).unwrap();

    let opened = non_unix::open_dir_nofollow(&real_dir).unwrap();
    non_unix::write_atomic(&opened, &decoy_dir, "target.json", br#"{"pinned":true}"#).unwrap();

    assert_eq!(
        fs::read_to_string(real_dir.join("target.json")).unwrap(),
        r#"{"pinned":true}"#
    );
    assert!(!decoy_dir.join("target.json").exists());

    assert!(non_unix::is_transient_replace_error(
        &io::Error::from_raw_os_error(5)
    ));
    assert!(non_unix::is_transient_replace_error(
        &io::Error::from_raw_os_error(32)
    ));
    assert!(!non_unix::is_transient_replace_error(&io::Error::new(
        io::ErrorKind::NotFound,
        "missing"
    )));
}

#[cfg(unix)]
#[test]
fn non_unix_helpers_reject_symlinks() {
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let secret = outside.path().join("secret.txt");
    fs::write(&secret, "secret").unwrap();

    let link_dir = root.path().join("linked-dir");
    let link_file = root.path().join("linked.txt");
    std::os::unix::fs::symlink(outside.path(), &link_dir).unwrap();
    std::os::unix::fs::symlink(&secret, &link_file).unwrap();

    let dir_err = non_unix::open_dir_nofollow(&link_dir).err().unwrap();
    assert!(is_symlink_error(&dir_err));

    let ensure_err = non_unix::ensure_dir_nofollow(&link_dir).err().unwrap();
    assert!(is_symlink_error(&ensure_err));

    let file_err = non_unix::open_file_nofollow(&link_file).err().unwrap();
    assert!(is_symlink_error(&file_err));

    let parent = non_unix::open_dir_nofollow(root.path()).unwrap();
    let unlink_err = non_unix::unlink_nofollow(&parent, "linked.txt")
        .err()
        .unwrap();
    assert!(is_symlink_error(&unlink_err));

    let write_err = non_unix::write_atomic(&parent, root.path(), "linked.txt", b"x")
        .err()
        .unwrap();
    assert!(is_symlink_error(&write_err));

    let lock_target = root.path().join("lock-test");
    fs::create_dir_all(&lock_target).unwrap();
    std::os::unix::fs::symlink(&secret, lock_target.join(".codeberg-dir.lock")).unwrap();
    let lock_err = non_unix::lock_dir(&lock_target).err().unwrap();
    assert!(is_symlink_error(&lock_err));
}

#[cfg(unix)]
#[test]
fn unix_write_atomic_renames_via_dir_fd_when_path_is_swapped_to_symlink() {
    let root = tempdir().unwrap();
    let original = root.path().join("store");
    let moved = root.path().join("store-moved");
    let outside = root.path().join("outside");
    fs::create_dir_all(&original).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let dir = open_dir_nofollow(&original).unwrap();
    fs::rename(&original, &moved).unwrap();
    std::os::unix::fs::symlink(&outside, &original).unwrap();

    let version = write_atomic(&dir, &original, "pinned.json", br#"{"safe":true}"#).unwrap();
    assert!(!version.is_empty());
    assert_eq!(
        fs::read_to_string(moved.join("pinned.json")).unwrap(),
        r#"{"safe":true}"#
    );
    assert!(!outside.join("pinned.json").exists());

    let leftover_temps: Vec<_> = fs::read_dir(&moved)
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(".codeberg-tmp-"))
        })
        .collect();
    assert!(leftover_temps.is_empty());
}
