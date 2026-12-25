pub(super) fn table(line: &str) -> Option<String> {
    let text = line.split('#').next()?.trim();
    let key = text
        .strip_prefix("[[")
        .and_then(|s| s.strip_suffix("]]"))
        .or_else(|| text.strip_prefix('[')?.strip_suffix(']'))?;

    Some(key.trim().into())
}

pub(super) fn yaml(line: &str) -> Option<String> {
    if line.starts_with([' ', '\t', '#', '-']) {
        return None;
    }

    let (at, _) = line.match_indices(':').find(|(at, _)| {
        let rest = &line[at + 1..];
        rest.is_empty() || rest.starts_with(char::is_whitespace)
    })?;

    let raw = line[..at].trim();
    if !raw.starts_with(['\'', '"']) && raw.contains(['{', '[']) {
        return None;
    }

    let key = raw.trim_matches(['\'', '"']);
    (!key.is_empty()).then(|| key.into())
}

#[derive(Default)]
pub(super) struct Headings {
    fence: Option<(char, usize)>,
    stack: Vec<(usize, String)>,
}

impl Headings {
    pub(super) fn next(&mut self, line: &str) -> Option<String> {
        let trimmed = line.trim_start_matches(' ');
        if line.len() - trimmed.len() > 3 {
            return None;
        }

        let marker = trimmed.chars().next()?;
        let n = trimmed.chars().take_while(|&c| c == marker).count();

        if let Some((open, width)) = self.fence {
            if marker == open && n >= width && trimmed[n..].trim().is_empty() {
                self.fence = None;
            }
            return None;
        }

        if matches!(marker, '`' | '~') && n >= 3 {
            self.fence = Some((marker, n));
            return None;
        }

        if marker != '#' || n > 6 {
            return None;
        }

        let rest = &trimmed[n..];
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            return None;
        }

        let bare = rest.trim_end_matches('#');
        let title = if bare.ends_with(char::is_whitespace) {
            bare
        } else {
            rest
        }
        .trim();

        self.stack.retain(|(depth, _)| *depth < n);
        self.stack.push((n, title.to_owned()));

        Some(
            self.stack
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join(" > "),
        )
    }
}
