//! Markdown renderer for portable memory packs matching `portable/markdown.ts`.

use std::collections::BTreeMap;

use crate::knowledge::portable_types::{
    PortableEntry, PortableKind, PortableMemoryPack, PortableProvenance,
};

const GUIDANCE: &str = "Codeberg keeps this memory up to date from investigations a person confirmed. Use it to answer questions, query data and call APIs without reading the source code.\n\n\
- Each entry was true at the source versions below; the system may have changed since.\n\
- **Source-verified** entries were checked against the code. **User-confirmed** entries were confirmed by a person.\n\
- Prefer high-confidence entries, and say when an answer relies on a low-confidence one or a caveat.\n\
- Examples are templates: replace placeholders such as `<customer_id>` before running them, and never guess values.";

/// Renders a standalone Markdown document matching `agent/src/core/learning/portable/markdown.ts`.
pub fn render_portable_markdown(pack: &PortableMemoryPack, title: &str) -> String {
    let mut sections = vec![
        format!("# {title}"),
        format!("Updated {}.", pack.generated_at),
        GUIDANCE.to_owned(),
        render_source_versions(&pack.repositories),
    ];

    for (kind, heading) in PortableKind::ALL {
        let matching: Vec<&PortableEntry> = pack
            .entries
            .iter()
            .filter(|entry| entry.kind == kind)
            .collect();

        if !matching.is_empty() {
            sections.push(format!("## {heading}"));

            for entry in matching {
                sections.push(render_entry(entry));
            }
        }
    }

    if !pack.notes.is_empty() {
        let notes = pack
            .notes
            .iter()
            .map(|note| format!("- {} ({})", one_line(&note.statement), note.kind))
            .collect::<Vec<_>>()
            .join("\n");
        sections.push(format!("## How the user works\n\n{notes}"));
    }

    if pack.entries.is_empty() && pack.notes.is_empty() {
        sections.push("No confirmed memory is available yet.".to_owned());
    }

    format!("{}\n", sections.join("\n\n"))
}

fn render_source_versions(repositories: &BTreeMap<String, String>) -> String {
    if repositories.is_empty() {
        return "## Source versions\n\nNo commits recorded.".to_owned();
    }

    let mut lines = vec![
        "## Source versions".to_owned(),
        String::new(),
        "| Repository | Commit |".to_owned(),
        "| --- | --- |".to_owned(),
    ];

    for (repo, commit) in repositories {
        lines.push(format!("| {repo} | `{commit}` |"));
    }

    lines.join("\n")
}

fn render_entry(entry: &PortableEntry) -> String {
    let provenance = match entry.source.provenance {
        PortableProvenance::SourceVerified => "source-verified",
        PortableProvenance::UserConfirmed => "user-confirmed",
    };
    let updated: String = entry.source.updated_at.chars().take(10).collect();

    let mut lines = vec![
        format!("### {}", one_line(&entry.title)),
        format!(
            "_Confidence: {} · {provenance} · updated {updated}_",
            entry.source.confidence.as_str()
        ),
    ];

    if !entry.summary.is_empty() {
        lines.push(one_line(&entry.summary));
    }

    if !entry.facts.is_empty() {
        lines.push(
            entry
                .facts
                .iter()
                .map(|fact| format!("- {}", one_line(fact)))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }

    if !entry.fields.is_empty() {
        let mut table = vec!["| Field | Meaning |".to_owned(), "| --- | --- |".to_owned()];

        for field in &entry.fields {
            let name = escape_cell(&field.name);
            let meaning = escape_cell(&field.meaning);
            table.push(format!("| `{name}` | {meaning} |"));
        }

        lines.push(table.join("\n"));
    }

    if !entry.steps.is_empty() {
        lines.push(
            entry
                .steps
                .iter()
                .enumerate()
                .map(|(idx, step)| format!("{}. {}", idx + 1, one_line(step)))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }

    for example in &entry.examples {
        lines.push(format!(
            "{}\n\n{}",
            one_line(&example.description),
            fenced(&example.text)
        ));
    }

    if !entry.caveats.is_empty() {
        lines.push(
            entry
                .caveats
                .iter()
                .map(|caveat| format!("- Caveat: {}", one_line(caveat)))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }

    lines.join("\n\n")
}

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fenced(text: &str) -> String {
    let mut longest = 0usize;
    let mut current = 0usize;

    for ch in text.chars() {
        if ch == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }

    let ticks = "`".repeat(longest.max(2) + 1);
    format!("{ticks}\n{text}\n{ticks}")
}
