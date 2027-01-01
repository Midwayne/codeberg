use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSkill {
    pub name: String,
    pub description: String,
}

/// Parse a `SKILL.md` document. Returns `None` without a usable name and description.
pub fn parse_skill_document(text: &str, fallback_name: &str) -> Option<ParsedSkill> {
    let normalized = text.replace("\r\n", "\n");
    let (fields, body) = split_and_parse_frontmatter(&normalized);

    let name = fields
        .get("name")
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| fallback_name.trim().to_owned());

    let description = fields
        .get("description")
        .filter(|value| !value.is_empty())
        .cloned()
        .or_else(|| first_paragraph(body))?;

    if name.is_empty() || description.is_empty() {
        return None;
    }

    Some(ParsedSkill { name, description })
}

fn split_and_parse_frontmatter(text: &str) -> (HashMap<String, String>, &str) {
    let stripped = text.trim_start_matches('\u{feff}');
    let Some((first, rest)) = stripped.split_once('\n') else {
        return (HashMap::new(), text);
    };

    if first.trim() != "---" {
        return (HashMap::new(), text);
    }

    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim() == "---" {
            let yaml = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return (parse_yaml_scalars(yaml), body);
        }
        offset += line.len();
    }

    (HashMap::new(), text)
}

/// Parse top-level scalar fields from YAML frontmatter while rejecting anchors/aliases.
fn parse_yaml_scalars(yaml: &str) -> HashMap<String, String> {
    let lines: Vec<&str> = yaml.lines().collect();

    for line in &lines {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') && contains_yaml_alias_or_anchor(trimmed) {
            return HashMap::new();
        }
    }

    let mut fields = HashMap::new();
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index];
        if line.trim().is_empty()
            || line.trim_start().starts_with('#')
            || line.starts_with([' ', '\t'])
        {
            index += 1;
            continue;
        }

        let Some((raw_key, raw_value)) = line.split_once(':') else {
            return HashMap::new();
        };

        let key = raw_key.trim().trim_matches(['"', '\'']);
        let val = raw_value.trim();

        if matches!(val, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
            let (block_text, next_index) =
                read_block_scalar(&lines, index + 1, val.starts_with('>'));
            if !block_text.is_empty() {
                fields.insert(key.to_owned(), block_text);
            }
            index = next_index;
            continue;
        }

        if let Some(scalar) = parse_inline_scalar(val) {
            fields.insert(key.to_owned(), scalar);
        }

        index += 1;
    }

    fields
}

fn read_block_scalar(lines: &[&str], start: usize, folded: bool) -> (String, usize) {
    let mut block = Vec::new();
    let mut index = start;

    while index < lines.len() {
        let next = lines[index];
        if next.starts_with([' ', '\t']) || next.trim().is_empty() {
            block.push(next.trim());
            index += 1;
        } else {
            break;
        }
    }

    let joined = if folded {
        block.join(" ")
    } else {
        block.join("\n")
    };

    (joined.trim().to_owned(), index)
}

fn contains_yaml_alias_or_anchor(line: &str) -> bool {
    let Some((_, value)) = line.split_once(':') else {
        return false;
    };

    let trimmed = value.trim();
    if trimmed.starts_with('"') || trimmed.starts_with('\'') {
        return false;
    }

    trimmed.starts_with('*') || trimmed.starts_with('&')
}

fn parse_inline_scalar(val: &str) -> Option<String> {
    if val.is_empty() || val == "~" || val == "null" || val.starts_with(['[', '{']) {
        return None;
    }

    if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        let decoded = serde_json::from_str::<String>(val)
            .ok()
            .unwrap_or_else(|| val[1..val.len() - 1].to_owned());
        let trimmed = decoded.trim().to_owned();
        return (!trimmed.is_empty()).then_some(trimmed);
    }

    if val.len() >= 2 && val.starts_with('\'') && val.ends_with('\'') {
        let decoded = val[1..val.len() - 1].replace("''", "'");
        let trimmed = decoded.trim().to_owned();
        return (!trimmed.is_empty()).then_some(trimmed);
    }

    let without_comment = val.split(" #").next().unwrap_or(val).trim();
    (!without_comment.is_empty()).then(|| without_comment.to_owned())
}

fn first_paragraph(body: &str) -> Option<String> {
    let mut words = Vec::new();

    for line in body.lines().map(str::trim) {
        if line.is_empty() && !words.is_empty() {
            break;
        }

        if !line.starts_with('#') {
            words.extend(line.split_whitespace());
        }
    }

    let units: Vec<u16> = words.join(" ").encode_utf16().take(500).collect();
    (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
}
