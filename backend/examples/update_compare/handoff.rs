use serde::Deserialize;
use std::io::Read;

const MAX_BYTES: u64 = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Handoff {
    version: u8,
    pub(super) port: u16,
    pub(super) token: String,
}

fn decode(input: impl Read) -> Option<Handoff> {
    let mut bytes = Vec::new();
    input.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > MAX_BYTES as usize {
        return None;
    }

    let value: Handoff = serde_json::from_slice(&bytes).ok()?;
    if value.version != 1 || value.port == 0 || value.token.len() != 64 {
        return None;
    }

    let valid = value
        .token
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    valid.then_some(value)
}

/// Reject invalid input without including any bytes from the private pipe in errors.
pub(super) fn read(input: impl Read) -> Result<Handoff, &'static str> {
    decode(input).ok_or("invalid update handoff")
}

#[cfg(test)]
mod tests {
    use super::{decode, MAX_BYTES};
    use serde_json::json;

    #[test]
    fn preserves_the_port_and_token_and_rejects_wrong_or_extra_fields() {
        let token = "ab".repeat(32);
        let value = json!({"version":1, "port":43105, "token":token});
        let received = decode(value.to_string().as_bytes()).unwrap();

        assert_eq!(received.port, 43105);
        assert!(received.token == token);

        for (key, invalid) in [
            ("version", json!(2)),
            ("port", json!(0)),
            ("port", json!(65536)),
            ("host", json!("localhost")),
            ("token", json!("a".repeat(63))),
            ("token", json!("Z".repeat(64))),
        ] {
            let mut altered = value.clone();
            altered[key] = invalid;
            assert!(decode(altered.to_string().as_bytes()).is_none());
        }
    }

    #[test]
    fn refuses_truncated_duplicate_and_oversized_payloads() {
        let body = json!({"version":1, "port":1, "token":"ab".repeat(32)}).to_string();
        assert!(decode(&body.as_bytes()[1..]).is_none());
        assert!(decode(format!("{body}{body}").as_bytes()).is_none());

        let oversized = format!("{body}{}", " ".repeat(MAX_BYTES as usize));
        assert!(decode(oversized.as_bytes()).is_none());
    }
}
