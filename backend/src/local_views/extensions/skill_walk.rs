use super::super::io::{
    open_dir_nofollow, open_sub_dir_nofollow, read_bounded_file, read_bounded_in,
    DEFAULT_JSON_LIMIT, SKILL_FILE_LIMIT,
};
use super::super::LocalViewResult;
use super::skill_parse::parse_skill_document;
use super::{check_cancelled, ExtensionsQuery};
use crate::platform::Dir;
use serde::Serialize;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const MAX_SKILL_DEPTH: usize = 5;
const SKIP_DIRS: [&str; 4] = ["node_modules", ".git", "dist", "build"];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SkillEntry {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub scope: &'static str,
}

/// Discover `SKILL.md` files across user global roots and optional project storage.
pub fn discover_skills(
    query: &ExtensionsQuery,
    include_disabled: bool,
    cancel: Option<&AtomicBool>,
) -> LocalViewResult<Vec<SkillEntry>> {
    discover_skill_paths(query, include_disabled, cancel)
        .map(|items| items.into_iter().map(|(entry, _)| entry).collect())
}

/// Discover `SKILL.md` files along with their resolved file paths.
pub fn discover_skill_paths(
    query: &ExtensionsQuery,
    include_disabled: bool,
    cancel: Option<&AtomicBool>,
) -> LocalViewResult<Vec<(SkillEntry, PathBuf)>> {
    check_cancelled(cancel)?;

    let disabled = match &query.project_home {
        Some(project_home) => read_disabled_names(project_home, "skills"),
        None => HashSet::new(),
    };

    let mut roots: Vec<(PathBuf, &'static str)> = vec![
        (query.user_home.join(".agents").join("skills"), "global"),
        (query.codeberg_home.join("skills"), "global"),
    ];

    if let Some(project_home) = &query.project_home {
        roots.push((project_home.join("skills"), "project"));
    }

    let mut by_name: BTreeMap<String, (SkillEntry, PathBuf)> = BTreeMap::new();

    for (root, scope) in roots {
        check_cancelled(cancel)?;

        let Ok(root_dir) = open_dir_nofollow(&root) else {
            continue;
        };

        walk_skills(&root, &root_dir, 0, scope, &disabled, cancel, &mut by_name)?;
    }

    let mut skills: Vec<(SkillEntry, PathBuf)> = by_name
        .into_values()
        .filter(|(skill, _)| include_disabled || skill.enabled)
        .collect();

    skills.sort_by(|(left, _), (right, _)| compare_names(&left.name, &right.name));

    Ok(skills)
}

/// Lenient read of `<project_home>/<kind>-disabled.json`; missing/invalid turns nothing off.
pub(super) fn read_disabled_names(project_home: &Path, kind: &str) -> HashSet<String> {
    let path = project_home.join(format!("{kind}-disabled.json"));
    let Ok(Some(bytes)) = read_bounded_file(&path, DEFAULT_JSON_LIMIT) else {
        return HashSet::new();
    };

    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&bytes) else {
        return HashSet::new();
    };

    map.get("disabled")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

fn walk_skills(
    path: &Path,
    dir: &Dir,
    depth: usize,
    scope: &'static str,
    disabled: &HashSet<String>,
    cancel: Option<&AtomicBool>,
    out: &mut BTreeMap<String, (SkillEntry, PathBuf)>,
) -> LocalViewResult<()> {
    check_cancelled(cancel)?;
    if depth > MAX_SKILL_DEPTH {
        return Ok(());
    }

    let Ok(read_dir) = fs::read_dir(path) else {
        return Ok(());
    };

    let mut entries: Vec<_> = read_dir.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());

    let fallback = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .trim();

    for entry in entries {
        check_cancelled(cancel)?;

        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }

        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            continue;
        };

        if SKIP_DIRS.contains(&name) {
            continue;
        }

        if file_type.is_dir() {
            let Ok(child_dir) = open_sub_dir_nofollow(dir, name) else {
                continue;
            };
            walk_skills(
                &path.join(name),
                &child_dir,
                depth + 1,
                scope,
                disabled,
                cancel,
                out,
            )?;
        } else if file_type.is_file() && name == "SKILL.md" {
            let Ok(Some(bytes)) = read_bounded_in(dir, name, SKILL_FILE_LIMIT) else {
                continue;
            };
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            let Some(parsed) = parse_skill_document(&text, fallback) else {
                continue;
            };

            let enabled = !disabled.contains(&parsed.name);
            out.insert(
                parsed.name.clone(),
                (
                    SkillEntry {
                        name: parsed.name,
                        description: parsed.description,
                        enabled,
                        scope,
                    },
                    path.join(name),
                ),
            );
        }
    }

    Ok(())
}

fn compare_names(left: &str, right: &str) -> Ordering {
    left.to_lowercase()
        .cmp(&right.to_lowercase())
        .then_with(|| left.cmp(right))
}
