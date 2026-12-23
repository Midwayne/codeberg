use crate::api::{number, Result, MISSING};
use serde_json::{json, Value};
use std::{io::Read, path::Path};

const LIMIT: usize = 64 * 1024;

fn append(buffer: &mut Vec<u8>, bytes: &[u8]) {
    let room = LIMIT + 1 - buffer.len();
    buffer.extend_from_slice(&bytes[..room.min(bytes.len())]);
}

pub fn read(path: &Path, a: &Value) -> Result<Value> {
    if !path.is_file() {
        return Err(MISSING);
    }
    let mut file = std::fs::File::open(path)?;
    let first = number(a, "start_line", 1);
    let last = number(a, "end_line", usize::MAX).max(first);

    // Preserve the final line separately until the requested range is reached.
    let mut tail = Vec::new();
    let mut window = Vec::new();
    let mut line = 1;
    let mut buffer = [0; LIMIT];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        for part in buffer[..count].split_inclusive(|b| *b == b'\n') {
            let segment = part.strip_suffix(b"\n").unwrap_or(part);
            if line < first {
                append(&mut tail, segment);
            } else if line <= last {
                append(&mut window, segment);
            }
            if segment.len() != part.len() {
                if line >= first && line < last {
                    append(&mut window, b"\n")
                }
                line += 1;
                tail.clear();
            }
        }
    }
    if line < first {
        window = tail
    }
    let truncated = window.len() > LIMIT;
    window.truncate(LIMIT);
    let mut value = json!({
    "content":String::from_utf8_lossy(&window),
    "start_line":first.min(line),
    "end_line":last.min(line),
    "total_lines":line
    });
    if truncated {
        value["truncated"] = json!(true)
    }
    Ok(value)
}
