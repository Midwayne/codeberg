use crate::api::{number, Result, MISSING};
use serde_json::{json, Value};
use std::{io::Read, path::Path};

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

pub fn read(path: &Path, args: &Value) -> Result<Value> {
    if !path.is_file() {
        return Err(MISSING);
    }

    let mut file = std::fs::File::open(path)?;
    let mut window = LineWindow::new(args);
    let mut buffer = [0; LIMIT];

    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }

        for part in buffer[..count].split_inclusive(|&byte| byte == b'\n') {
            window.consume(part);
        }
    }

    Ok(window.finish())
}
