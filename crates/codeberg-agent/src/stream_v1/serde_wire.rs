//! Serde serialization and deserialization for `UiStreamChunk`.

use serde::{
    de::Error as DeError, ser::Error as SerError, Deserialize, Deserializer, Serialize, Serializer,
};
use serde_json::Value;

use super::chunk::UiStreamChunk;
use super::wire_types::StandardWire;

#[derive(Serialize)]
struct DataWire<'a> {
    #[serde(rename = "type")]
    wire_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transient: &'a Option<bool>,
    data: &'a Value,
}

impl Serialize for UiStreamChunk {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Data {
                kind,
                id,
                transient,
                data,
            } => {
                if kind.is_empty() {
                    return Err(S::Error::custom("data chunk kind must not be empty"));
                }

                let wire = DataWire {
                    wire_type: format!("data-{kind}"),
                    id,
                    transient,
                    data,
                };

                wire.serialize(serializer)
            }
            other => StandardWire::from_chunk(other).serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for UiStreamChunk {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let obj = value
            .as_object()
            .ok_or_else(|| D::Error::custom("stream chunk must be a JSON object"))?;

        let kind = obj
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| D::Error::custom("stream chunk missing string 'type' field"))?;

        if let Some(suffix) = kind.strip_prefix("data-") {
            if suffix.is_empty() {
                return Err(D::Error::custom(
                    "data-* chunk type must have a non-empty suffix",
                ));
            }

            let data = obj
                .get("data")
                .cloned()
                .ok_or_else(|| D::Error::custom("data-* chunk missing 'data' field"))?;

            return Ok(Self::Data {
                kind: suffix.to_owned(),
                id: obj.get("id").and_then(Value::as_str).map(str::to_owned),
                transient: obj.get("transient").and_then(Value::as_bool),
                data,
            });
        }

        let wire: StandardWire = serde_json::from_value(value).map_err(D::Error::custom)?;

        Ok(wire.into_chunk())
    }
}
