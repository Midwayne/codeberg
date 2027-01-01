use serde_json::Value;
use serde_saphyr::{Budget, Options};
use std::{fs, path::Path};

pub(super) fn read(path: &Path) -> Option<(String, String)> {
    let fallback = path.parent()?.file_name()?.to_str()?.trim();
    let text = fs::read_to_string(path).ok()?.replace("\r\n", "\n");
    let (fields, body) = frontmatter(&text);

    let name = scalar(&fields["name"]).unwrap_or_else(|| fallback.to_owned());
    let description = scalar(&fields["description"]).or_else(|| paragraph(body))?;

    (!name.is_empty()).then_some((name, description))
}

fn frontmatter(text: &str) -> (Value, &str) {
    let Some((first, rest)) = text.trim_start_matches('\u{feff}').split_once('\n') else {
        return (Value::Null, text);
    };
    if first.trim() != "---" {
        return (Value::Null, text);
    }

    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim() == "---" {
            return (fields(&rest[..offset]), &rest[offset + line.len()..]);
        }
        offset += line.len();
    }

    (Value::Null, text)
}

fn fields(yaml: &str) -> Value {
    let mut options = Options::default();
    let budget = options.budget.get_or_insert_with(Budget::default);
    budget.max_aliases = 0;

    serde_saphyr::from_str_with_options(yaml, options).unwrap_or_default()
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        Value::String(_) | Value::Array(_) | Value::Object(_) | Value::Null => None,
    }
}

fn paragraph(body: &str) -> Option<String> {
    let mut words = Vec::new();
    for line in body.lines().map(str::trim) {
        if line.is_empty() && !words.is_empty() {
            break;
        }

        if !line.starts_with('#') {
            words.extend(line.split_whitespace());
        }
    }

    let units: Vec<_> = words.join(" ").encode_utf16().take(500).collect();
    (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
}
