//! Compare extension listings on trusted, disposable fixture trees only.
mod document;

use icu_collator::Collator;
use icu_locale_core::Locale;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::{env, fs, io};

#[derive(Serialize)]
struct Skill {
    name: String,
    description: String,
    scope: &'static str,
    enabled: bool,
}

fn disabled(project: &Path) -> HashSet<String> {
    let Ok(bytes) = fs::read(project.join("skills-disabled.json")) else {
        return HashSet::new();
    };

    let config: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    config["disabled"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

fn walk(dir: &Path, depth: usize, visit: &mut impl FnMut(&Path)) {
    if depth > 5 || dir.is_symlink() {
        return;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };

        let name = entry.file_name();
        if matches!(
            name.to_str(),
            Some("node_modules" | ".git" | "dist" | "build")
        ) {
            continue;
        }

        if kind.is_dir() {
            walk(&entry.path(), depth + 1, visit);
        } else if kind.is_file() && name == "SKILL.md" {
            visit(&entry.path());
        }
    }
}

fn discover(home: &Path, project: &Path) -> Vec<Skill> {
    let disabled = disabled(project);
    let mut skills = BTreeMap::new();

    for (root, scope) in [
        (home.join(".agents/skills"), "global"),
        (home.join("skills"), "global"),
        (project.join("skills"), "project"),
    ] {
        walk(&root, 0, &mut |file| {
            if let Some((name, description)) = document::read(file) {
                let enabled = !disabled.contains(&name);
                skills.insert(
                    name.clone(),
                    Skill {
                        name,
                        description,
                        scope,
                        enabled,
                    },
                );
            }
        });
    }

    skills.into_values().collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [home, project, locale] = args.as_slice() else {
        return Err("expected HOME PROJECT_HOME LOCALE".into());
    };

    let locale = locale.parse::<Locale>()?;
    let collator = Collator::try_new(locale.into(), Default::default())?;
    let mut skills = discover(Path::new(home), Path::new(project));
    skills.sort_by(|a, b| collator.compare(&a.name, &b.name));

    serde_json::to_writer(io::stdout().lock(), &skills)?;
    Ok(())
}
