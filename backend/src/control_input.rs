//! Versioned loopback credentials. Never include bytes from the pipe in errors.
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::io::Read;

const MAX_BYTES: u64 = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Handoff {
    version: u8,
    pub(crate) port: u16,
    pub(crate) token: String,
}

impl Handoff {
    fn valid(&self) -> bool {
        self.version == 1
            && self.port != 0
            && self.token.len() == 64
            && self
                .token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

fn bounded<T: DeserializeOwned>(input: impl Read) -> Option<T> {
    let mut bytes = Vec::new();
    input.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > MAX_BYTES as usize {
        return None;
    }

    serde_json::from_slice(&bytes).ok()
}

fn decode(input: impl Read) -> Option<Handoff> {
    bounded(input).filter(Handoff::valid)
}

pub(crate) fn read(input: impl Read) -> Result<Handoff, &'static str> {
    decode(input).ok_or("invalid update handoff")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlPair {
    search: Handoff,
    update: Handoff,
}

/// Validate both inputs offline without exposing a credential to the caller.
pub fn check_pair(input: impl Read) -> Result<(), &'static str> {
    let pair: ControlPair = bounded(input).ok_or("invalid control pair")?;

    if !pair.search.valid()
        || !pair.update.valid()
        || pair.search.port == pair.update.port
        || pair.search.token == pair.update.token
    {
        return Err("invalid control pair");
    }

    Ok(())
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
