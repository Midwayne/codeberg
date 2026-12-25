//! Lenient environment settings: case-insensitive words, and invalid numbers
//! fall back to their default with a warning instead of stopping the daemon.

use std::str::FromStr;

/// The trimmed, lowercased value, or `""` when unset.
pub(crate) fn word(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// True for 1, true, on or yes.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
pub(crate) fn enabled(name: &str) -> bool {
    matches!(word(name).as_str(), "1" | "true" | "on" | "yes")
}

/// False only for an explicit 0, false, off or no.
pub(crate) fn not_disabled(name: &str) -> bool {
    !matches!(word(name).as_str(), "0" | "false" | "off" | "no")
}

pub(crate) fn number<T: FromStr>(name: &str, default: T) -> T {
    let value = word(name);
    if value.is_empty() {
        return default;
    }

    value.parse().unwrap_or_else(|_| {
        eprintln!("Ignoring invalid {name}={value:?}; using the default");
        default
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_ignore_case_and_invalid_numbers_keep_the_default() {
        std::env::set_var("CODEBERG_SETTINGS_TEST_WORD", " Qdrant ");
        std::env::set_var("CODEBERG_SETTINGS_TEST_NUMBER", "lots");

        assert_eq!(word("CODEBERG_SETTINGS_TEST_WORD"), "qdrant");
        assert_eq!(number("CODEBERG_SETTINGS_TEST_NUMBER", 7u64), 7);
        assert!(!enabled("CODEBERG_SETTINGS_TEST_UNSET"));
        assert!(not_disabled("CODEBERG_SETTINGS_TEST_UNSET"));
    }
}
