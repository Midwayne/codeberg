use crate::api::{number, Result, MISSING};
use serde_json::{json, Value};
use std::{io::Read, path::Path};
use tokio_util::sync::CancellationToken;

const LIMIT: usize = 64 * 1024;

fn append(buffer: &mut Vec<u8>, bytes: &[u8]) {
    let room = LIMIT + 1 - buffer.len();
    buffer.extend_from_slice(&bytes[..room.min(bytes.len())]);
}

struct LineWindow {
    first: usize,
    last: usize,
    line: usize,
    tail: Vec<u8>,
    content: Vec<u8>,
}

impl LineWindow {
    fn new(args: &Value) -> Self {
        let first = number(args, "start_line", 1);
        let last = number(args, "end_line", usize::MAX).max(first);

        Self {
            first,
            last,
            line: 1,
            tail: Vec::new(),
            content: Vec::new(),
        }
    }

    /// Feed the next bytes of the file. Past the requested range only the
    /// line count still matters, so the rest is counted, not copied.
    fn feed(&mut self, bytes: &[u8]) {
        let mut rest = bytes;

        while !rest.is_empty() && self.line <= self.last {
            let end = memchr::memchr(b'\n', rest).map_or(rest.len(), |at| at + 1);

            self.consume(&rest[..end]);
            rest = &rest[end..];
        }

        self.line += memchr::memchr_iter(b'\n', rest).count();
    }

    fn consume(&mut self, part: &[u8]) {
        let segment = part.strip_suffix(b"\n").unwrap_or(part);

        // Keep the last line in case the requested range starts beyond EOF.
        if self.line < self.first {
            append(&mut self.tail, segment);
        } else if self.line <= self.last {
            append(&mut self.content, segment);
        }

        if part.ends_with(b"\n") {
            if (self.first..self.last).contains(&self.line) {
                append(&mut self.content, b"\n");
            }

            self.line += 1;
            self.tail.clear();
        }
    }

    fn finish(self) -> Value {
        let mut content = if self.line < self.first {
            self.tail
        } else {
            self.content
        };
        let truncated = content.len() > LIMIT;
        content.truncate(LIMIT);

        let mut result = json!({
            "content": String::from_utf8_lossy(&content),
            "start_line": self.first.min(self.line),
            "end_line": self.last.min(self.line),
            "total_lines": self.line,
        });

        if truncated {
            result["truncated"] = json!(true);
        }

        result
    }
}

pub fn read(
    path: &Path,
    label: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value> {
    if path.is_dir() {
        return Err(MISSING.with(format!("{label} is a directory (use list_dir)")));
    }

    let check = || {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(crate::api::Error::new(
                499,
                "READ_CANCELLED",
                "File read cancelled. Retry if needed.",
            ));
        }

        Ok(())
    };

    check()?;
    let mut file = std::fs::File::open(path)?;
    let mut window = LineWindow::new(args);
    let mut buffer = [0; LIMIT];

    loop {
        check()?;
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }

        window.feed(&buffer[..count]);
    }

    Ok(window.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original whole-file algorithm the streaming window must match.
    fn reference(data: &str, start: usize, end: usize) -> Value {
        let lines: Vec<_> = data.split('\n').collect();
        let total = lines.len();

        let start = start.max(1).min(total);
        let end = if end == 0 { total } else { end.min(total) }.max(start);

        let content = lines[start - 1..end].join("\n");
        let truncated = content.len() > LIMIT;
        let cut = &content.as_bytes()[..content.len().min(LIMIT)];

        let mut result = json!({
            "content": String::from_utf8_lossy(cut),
            "start_line": start,
            "end_line": end,
            "total_lines": total,
        });
        if truncated {
            result["truncated"] = json!(true);
        }
        result
    }

    #[test]
    fn line_windows_match_whole_file_semantics_for_every_range() {
        let long = format!("{}\n", "y".repeat(40)).repeat(30);
        let bodies = [
            "",
            "\n",
            "one\ntwo\nthree",
            "one\ntwo\nthree\n",
            "\n\na\n\n\nb\n\n",
            &long,
            &format!("short\n{}", "z".repeat(300)),
            "a\r\nb\r\nc\r\n",
            &format!("{}\n{}", "é".repeat(100), "ü".repeat(100)),
        ];
        let bounds = [0, 1, 2, 3, 5, 7, 30, 31, 32, 100];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");

        for body in bodies {
            std::fs::write(&path, body).unwrap();

            for start in bounds {
                for end in bounds {
                    let args = json!({"start_line": start, "end_line": end});
                    let got = read(&path, "f.txt", &args, None).unwrap();

                    assert_eq!(got, reference(body, start, end), "{body:?} [{start},{end}]");
                }
            }
        }
    }
}
