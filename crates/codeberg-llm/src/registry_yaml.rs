//! Ordered YAML deserialization helpers preserving `models.yml` declaration order.

use std::fmt;
use std::marker::PhantomData;

use serde::de::{self, Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::{Map, Value};

use crate::error::LlmError;

macro_rules! invalid_non_map_visits {
    ($invalid:expr) => {
        fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
            Ok($invalid)
        }

        fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
            Ok($invalid)
        }

        fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
            Ok($invalid)
        }

        fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
            Ok($invalid)
        }

        fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
            Ok($invalid)
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok($invalid)
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok($invalid)
        }

        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            while seq.next_element::<de::IgnoredAny>()?.is_some() {}
            Ok($invalid)
        }
    };
}

/// Parsed top-level `models.yml` document preserving provider declaration order.
#[derive(Debug)]
pub(crate) struct RawCatalog {
    pub providers: Vec<(String, RawProviderEntry)>,
    pub decisions: Option<Value>,
}

/// Either a valid provider mapping or a non-mapping YAML value.
#[derive(Debug)]
pub(crate) enum RawProviderEntry {
    Map(RawProvider),
    Invalid,
}

/// Raw provider section preserving `models` and `decision_models` declaration order.
#[derive(Debug)]
pub(crate) struct RawProvider {
    pub fields: Map<String, Value>,
    pub models: Option<MaybeOrderedMap<Value>>,
    pub decision_models: Option<MaybeOrderedMap<Value>>,
}

/// Preserves whether a YAML value was a mapping (in declaration order) or another type.
#[derive(Debug)]
pub(crate) enum MaybeOrderedMap<V> {
    Map(Vec<(String, V)>),
    Invalid,
}

pub(crate) fn parse_raw_catalog(yaml: &str) -> Result<RawCatalog, LlmError> {
    let root: RawRoot = serde_saphyr::from_str(yaml)
        .map_err(|err| LlmError::Configuration(format!("invalid models.yml YAML: {err}")))?;

    match root {
        RawRoot::Map {
            providers: Some(MaybeOrderedMap::Map(providers)),
            decisions,
        } => Ok(RawCatalog {
            providers,
            decisions,
        }),
        RawRoot::Map { .. } => Err(LlmError::Configuration(
            "models.yml must contain providers with models".to_owned(),
        )),
        RawRoot::Invalid => Err(LlmError::Configuration(
            "models.yml root must be a mapping".to_owned(),
        )),
    }
}

enum RawRoot {
    Map {
        providers: Option<MaybeOrderedMap<RawProviderEntry>>,
        decisions: Option<Value>,
    },
    Invalid,
}

impl<'de> Deserialize<'de> for RawRoot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RootVisitor;

        impl<'de> Visitor<'de> for RootVisitor {
            type Value = RawRoot;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a YAML mapping")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut providers = None;
                let mut decisions = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "providers" => {
                            providers =
                                Some(map.next_value::<MaybeOrderedMap<RawProviderEntry>>()?);
                        }
                        "decisions" => decisions = Some(map.next_value::<Value>()?),
                        _ => {
                            let _ = map.next_value::<de::IgnoredAny>()?;
                        }
                    }
                }

                Ok(RawRoot::Map {
                    providers,
                    decisions,
                })
            }

            invalid_non_map_visits!(RawRoot::Invalid);
        }

        deserializer.deserialize_any(RootVisitor)
    }
}

impl<'de, V: Deserialize<'de>> Deserialize<'de> for MaybeOrderedMap<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OrderedVisitor<V>(PhantomData<V>);

        impl<'de, V: Deserialize<'de>> Visitor<'de> for OrderedVisitor<V> {
            type Value = MaybeOrderedMap<V>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a YAML mapping")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();

                while let Some((key, value)) = map.next_entry::<String, V>()? {
                    upsert_ordered(&mut entries, key, value);
                }

                Ok(MaybeOrderedMap::Map(entries))
            }

            invalid_non_map_visits!(MaybeOrderedMap::Invalid);
        }

        deserializer.deserialize_any(OrderedVisitor(PhantomData))
    }
}

impl<'de> Deserialize<'de> for RawProviderEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ProviderVisitor;

        impl<'de> Visitor<'de> for ProviderVisitor {
            type Value = RawProviderEntry;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a provider mapping")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut fields = Map::new();
                let mut models = None;
                let mut decision_models = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "models" => models = Some(map.next_value::<MaybeOrderedMap<Value>>()?),
                        "decision_models" => {
                            decision_models = Some(map.next_value::<MaybeOrderedMap<Value>>()?);
                        }
                        _ => {
                            fields.insert(key, map.next_value::<Value>()?);
                        }
                    }
                }

                Ok(RawProviderEntry::Map(RawProvider {
                    fields,
                    models,
                    decision_models,
                }))
            }

            invalid_non_map_visits!(RawProviderEntry::Invalid);
        }

        deserializer.deserialize_any(ProviderVisitor)
    }
}

fn upsert_ordered<V>(entries: &mut Vec<(String, V)>, key: String, value: V) {
    if let Some((_, slot)) = entries.iter_mut().find(|(k, _)| k == &key) {
        *slot = value;
    } else {
        entries.push((key, value));
    }
}
