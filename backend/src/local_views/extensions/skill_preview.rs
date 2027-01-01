use super::super::io::SKILL_FILE_LIMIT;
use super::super::{LocalViewError, LocalViewResult};
use super::skill_parse::parse_skill_document;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;

const INVALID_SKILL_DOC_MSG: &str = "Provide a skill name containing letters, numbers, dashes or underscores, and a description. SKILL.md needs a name in its frontmatter.";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SkillFilePreview {
    pub filename: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Validate a batch of uploaded skill files matching `POST /api/extensions/skills/preview`.
pub fn preview_skill_files(input: &Value) -> LocalViewResult<Vec<SkillFilePreview>> {
    let Some(files) = input.get("files").and_then(Value::as_array) else {
        return Err(LocalViewError::bad_request(
            "Choose between 1 and 20 skill files.",
        ));
    };

    if files.is_empty() || files.len() > 20 {
        return Err(LocalViewError::bad_request(
            "Choose between 1 and 20 skill files.",
        ));
    }

    let mut seen_names = HashSet::new();
    let mut previews = Vec::with_capacity(files.len());

    for file in files {
        previews.push(preview_single_file(file, &mut seen_names));
    }

    Ok(previews)
}

fn preview_single_file(file: &Value, seen_names: &mut HashSet<String>) -> SkillFilePreview {
    let filename = file
        .get("filename")
        .and_then(Value::as_str)
        .and_then(|raw| raw.rsplit(['/', '\\']).next())
        .filter(|name| !name.is_empty())
        .unwrap_or("Unknown file")
        .to_owned();

    if !has_markdown_extension(&filename) {
        return preview_error(filename, "Choose Markdown (.md) skill files.");
    }

    let Some(content) = file.get("content").and_then(Value::as_str) else {
        return preview_error(filename, "Each skill file must be at most 256 KB.");
    };

    if content.len() as u64 > SKILL_FILE_LIMIT {
        return preview_error(filename, "Each skill file must be at most 256 KB.");
    }

    let fallback = if filename.eq_ignore_ascii_case("skill.md") {
        ""
    } else {
        &filename[..filename.len() - 3]
    };

    let Some(parsed) = parse_skill_document(content, fallback) else {
        return preview_error(filename, INVALID_SKILL_DOC_MSG);
    };

    if !is_valid_skill_name(&parsed.name) {
        return preview_error(filename, INVALID_SKILL_DOC_MSG);
    }

    if !seen_names.insert(parsed.name.clone()) {
        return preview_error(
            filename,
            "Another selected skill has the same name. Import one file per skill.",
        );
    }

    SkillFilePreview {
        filename,
        name: Some(parsed.name),
        description: Some(parsed.description),
        error: None,
    }
}

fn preview_error(filename: String, message: &str) -> SkillFilePreview {
    SkillFilePreview {
        filename,
        name: None,
        description: None,
        error: Some(message.to_owned()),
    }
}

fn has_markdown_extension(filename: &str) -> bool {
    filename.len() >= 3 && filename[filename.len() - 3..].eq_ignore_ascii_case(".md")
}

fn is_valid_skill_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}
