use codeberg_d::read_citation;
use serde_json::json;
use std::fs;

#[test]
fn chooses_later_matching_line_without_reordering_other_copies() {
    let home = tempfile::tempdir().unwrap();
    let mut roots = String::new();
    for index in 0..10 {
        let root = home.path().join(index.to_string());
        fs::create_dir(&root).unwrap();
        fs::write(root.join("copy"), if index == 8 { "a\nb" } else { "a" }).unwrap();
        roots.push_str(&format!("r{index}\t{}\n", root.display()));
    }

    let result = read_citation(&roots, "copy", 2).unwrap().unwrap();
    assert_eq!(result["repo"], "r8");
    assert_eq!(
        result["alsoIn"],
        json!(["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r9"])
    );
}

#[test]
fn falls_back_to_literal_path_when_explicit_key_has_no_match() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir(home.path().join("x")).unwrap();
    fs::write(home.path().join("x/file"), "literal").unwrap();
    let roots = format!("x\t{}", home.path().display());

    let result = read_citation(&roots, "./x/file", 1).unwrap().unwrap();
    assert_eq!(result["path"], "x/file");
    assert_eq!(result["content"], "literal");
}
