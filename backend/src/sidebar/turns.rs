//! Consume one message at a time. Serde skips unknown fields including
//! attachments, text and tool payloads without constructing a transcript.
use serde::de::{SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;

#[derive(Deserialize)]
struct Message {
    role: Option<String>,
}

struct Turns;

impl<'de> Visitor<'de> for Turns {
    type Value = usize;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an array of chat messages")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut messages: A) -> Result<usize, A::Error> {
        let mut turns = 0;
        while let Some(message) = messages.next_element::<Message>()? {
            if message.role.as_deref() == Some("user") {
                turns += 1;
            }
        }

        Ok(turns)
    }
}

pub(super) fn count<'de, D: Deserializer<'de>>(data: D) -> Result<Option<usize>, D::Error> {
    data.deserialize_seq(Turns).map(Some)
}
