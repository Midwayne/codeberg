//! A local caller grants one write by creating a private, random transfer directory.
//! No HTTP-supplied filesystem path is accepted.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
};

pub(super) const TOOLS: &[&str] = &[
    "read_file",
    "grep",
    "glob",
    "list_dir",
    "tree",
    "head",
    "tail",
    "sed",
    "git_log",
    "git_blame",
    "get_architecture",
    "detect_changes",
];

pub(super) fn prepare(request: &Value, result: &Value) -> Option<Value> {
    let budget = request.get("budget")?;
    let name = request["name"].as_str()?;
    if !TOOLS.contains(&name) {
        return None;
    }
    let home = env::var_os("CODEBERG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".codeberg")))?;
    save(&home, budget, name, result)
}

fn save(home: &Path, budget: &Value, name: &str, result: &Value) -> Option<Value> {
    let ticket = budget["ticket"].as_str()?;
    if ticket.len() != 32 || !ticket.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let limit = budget["limit"].as_u64()? as usize;
    let compact = serde_json::to_string(result).ok()?;
    let wire = result.as_str().unwrap_or(&compact);
    if wire.len() <= limit || wire.encode_utf16().count() <= limit {
        return None;
    }

    let text = match result.as_str() {
        Some(raw) => raw.to_owned(),
        None => serde_json::to_string_pretty(result).ok()?,
    };
    let dir = home.join(".transfers").join(ticket);
    if dir.symlink_metadata().ok()?.is_symlink() {
        return None;
    }
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join("body"))
        .ok()?;
    file.write_all(text.as_bytes()).ok()?;
    file.sync_all().ok()?;

    let chars = text.encode_utf16().count();
    let head = part(text.chars(), 2000);
    let tail: String = part(text.chars().rev(), 1500).chars().rev().collect();
    let evidence = if name == "grep" {
        result.as_array()?.iter().take(20).collect::<Vec<_>>()
    } else {
        vec![]
    };

    Some(
        json!({"digest":format!("{:x}",Sha256::digest(text.as_bytes())),
      "chars":chars,"bytes":text.len(),"head":head,"tail":tail,"evidence":evidence,
      "count":result.as_array().map(Vec::len)}),
    )
}

fn part(chars: impl Iterator<Item = char>, mut room: usize) -> String {
    chars
        .take_while(|c| {
            if room < c.len_utf16() {
                return false;
            }
            room -= c.len_utf16();
            true
        })
        .collect()
}

#[test]
fn requires_an_unused_ticket_and_keeps_unicode_and_evidence() {
    let home = tempfile::tempdir().unwrap();
    let ticket = "a".repeat(32);
    let budget = json!({"ticket":ticket,"limit":4000});
    let data = json!(vec!["😀".repeat(201); 25]);
    assert!(save(home.path(), &budget, "grep", &data).is_none());
    let dir = home.path().join(".transfers").join(ticket);
    std::fs::create_dir_all(&dir).unwrap();
    let result = save(home.path(), &budget, "grep", &data).unwrap();
    assert_eq!(result["evidence"].as_array().unwrap().len(), 20);
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(dir.join("body")).unwrap()).unwrap(),
        data
    );
    assert!(save(home.path(), &budget, "grep", &data).is_none());
}
