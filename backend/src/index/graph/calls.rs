use crate::index::Chunk;
use tree_sitter::Node;

pub(super) struct Occurrence<'a> {
    pub name: &'a str,
    pub kind: &'static str,
    pub line: usize,
    pub receiver: Option<&'a str>,
}

impl Chunk {
    pub(super) fn call_sites(&self) -> impl Iterator<Item = Occurrence<'_>> {
        self.calls.iter().map(|(name, line, receiver)| Occurrence {
            name,
            kind: "calls",
            line: *line,
            receiver: receiver.as_deref(),
        })
    }

    pub(super) fn other_uses(&self) -> impl Iterator<Item = Occurrence<'_>> {
        self.uses.iter().map(|usage| Occurrence {
            name: &usage.name,
            kind: usage.kind,
            line: usage.line,
            receiver: None,
        })
    }
}

pub(in crate::index) fn call(node: Node, data: &str) -> Option<(String, usize, Option<String>)> {
    let mut target = match node.kind() {
        "call_expression" | "call" => node
            .child_by_field_name("function")
            .or_else(|| node.child_by_field_name("method"))
            .or_else(|| node.named_child(0))?,
        "new_expression" => node.child_by_field_name("constructor")?,
        "object_creation_expression" => node.child_by_field_name("type")?,
        "macro_invocation" => node.child_by_field_name("macro")?,
        "method_invocation" => node.child_by_field_name("name")?,
        _ => return None,
    };

    if target.kind() == "navigation_expression" {
        target = target.named_child(target.named_child_count().checked_sub(1)?)?;

        if target.kind() == "navigation_suffix" {
            target = target.named_child(0)?;
        }
    }

    while let Some(child) = target
        .child_by_field_name("field")
        .or_else(|| target.child_by_field_name("property"))
        .or_else(|| target.child_by_field_name("attribute"))
        .or_else(|| target.child_by_field_name("name"))
    {
        target = child;
    }

    if !target.kind().ends_with("identifier") {
        return None;
    }

    let prefix = &data[node.start_byte()..target.start_byte()];
    let receiver = prefix.trim_end().strip_suffix('.').map(|r| {
        r.rsplit(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
            .next()
            .unwrap_or("")
            .to_string()
    });

    Some((
        data[target.byte_range()].into(),
        node.start_position().row + 1,
        receiver,
    ))
}
