//! Stream late pages, literal matches and tails. Defer unsupported lines to
//! the JS segmenter so continuation positions and regex semantics stay exact.
use crate::Result;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

const MAX_BYTES: u64 = 50 * 1024 * 1024;

pub(super) fn scan(req: &Value) -> Result<Value> {
    let path = Path::new(req["file"].as_str().ok_or("missing path")?).canonicalize()?;
    if !path.starts_with(std::env::current_dir()?) {
        return Ok(Value::Null);
    }
    let file = File::open(path)?;
    let info = file.metadata()?;
    if !info.is_file() || info.len() > MAX_BYTES {
        return Ok(Value::Null);
    }

    let mut reader = BufReader::with_capacity(65536, file.take(MAX_BYTES + 1));
    let mode = req["mode"].as_str().ok_or("missing mode")?;
    let start = req["start"].as_u64().unwrap_or(1);
    let limit = req["limit"].as_u64().unwrap_or(100).clamp(1, 401) as usize;
    let needle = req["pattern"].as_str().unwrap_or_default().as_bytes();
    let regex = if mode == "regex" {
        if info.len() < 262144 {
            return Ok(Value::Null);
        }
        Some(
            regex::bytes::RegexBuilder::new(std::str::from_utf8(needle)?)
                .unicode(false)
                .size_limit(1024 * 1024)
                .build()?,
        )
    } else {
        None
    };
    let finder = memchr::memmem::Finder::new(needle);
    let mut rows = Vec::new();
    let mut tail = VecDeque::new();
    let mut bytes = Vec::new();
    let mut size = 0;
    let mut used = 0;
    let mut line = 0;
    let mut ended = false;

    while !ended {
        bytes.clear();
        let n = reader.read_until(b'\n', &mut bytes)?;
        used += n as u64;
        if used > MAX_BYTES || memchr::memchr(0, &bytes).is_some() {
            return Ok(Value::Null);
        }

        ended = bytes.last() != Some(&b'\n');
        if !ended {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        line += 1;
        if line < start {
            continue;
        }

        if mode == "tail" {
            if bytes.len() > 6000 {
                return Ok(Value::Null);
            }
            // Recycle the oldest buffer. Decode and serialize only survivors.
            tail.push_back((line, bytes));
            bytes = if tail.len() > limit {
                tail.pop_front().unwrap().1
            } else {
                Vec::new()
            };
            continue;
        }
        let (at, length) = if let Some(regex) = &regex {
            // On ASCII lines the byte offsets equal JS UTF-16 offsets.
            if !bytes.is_ascii() || bytes.contains(&b'\r') {
                return Ok(Value::Null);
            }
            let Some(found) = regex.find(&bytes) else {
                continue;
            };
            (found.start(), found.len())
        } else if mode == "grep" {
            let Some(pos) = finder.find(&bytes) else {
                continue;
            };
            (pos, req["length"].as_u64().unwrap_or(0) as usize)
        } else {
            (0, 0)
        };
        let text = std::str::from_utf8(&bytes)?;
        let units = text.encode_utf16().count();
        if units > 2000 {
            return Ok(Value::Null);
        }
        rows.push(json!({"line":line,"text":text,"column":1,"end":true,
            "index":text[..at].encode_utf16().count(),"length":length}));
        size += units;
        if rows.len() >= limit || (mode == "read" && size > 12000) {
            break;
        }
    }
    for (number, bytes) in tail {
        let text = std::str::from_utf8(&bytes)?;
        if text.encode_utf16().count() > 2000 {
            return Ok(Value::Null);
        }
        rows.push(json!({"line":number,"text":text,"column":1,"end":true}));
    }
    Ok(Value::Array(rows))
}
