//! Environment-free, pure JSON configuration parsing.
//!
//! The domain crate never touches the filesystem. Callers read config text
//! (for example from `DATA_DIR`) and pass it to [`parse_json`] or
//! [`parse_json_value`], keeping every rule deterministic and testable.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Error produced while decoding JSON configuration text.
#[derive(Debug, thiserror::Error)]
#[error("failed to parse config JSON: {0}")]
pub struct Error(#[source] serde_json::Error);

/// Parses JSON text and decodes it into `T`.
///
/// # Errors
///
/// Returns [`Error`] when the text is not valid JSON or does not decode into
/// `T`.
pub fn parse_json<T: DeserializeOwned>(raw: &str) -> Result<T, Error> {
    serde_json::from_str(raw).map_err(Error)
}

/// Decodes an already-parsed JSON value into `T`.
///
/// # Errors
///
/// Returns [`Error`] when the value does not decode into `T`.
pub fn parse_json_value<T: DeserializeOwned>(value: Value) -> Result<T, Error> {
    serde_json::from_value(value).map_err(Error)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::{parse_json, parse_json_value};

    #[derive(Debug, Deserialize, PartialEq)]
    struct Sample {
        name: String,
        #[serde(rename = "tickMs")]
        tick_ms: u64,
    }

    #[test]
    fn parses_valid_json_text() {
        let parsed = parse_json::<Sample>(r#"{"name": "world", "tickMs": 300000}"#).unwrap();
        assert_eq!(
            parsed,
            Sample {
                name: "world".to_string(),
                tick_ms: 300_000
            }
        );
    }

    #[test]
    fn rejects_malformed_json_text() {
        let err = parse_json::<Sample>(r#"{"name": "world", "tickMs": "soon"}"#).unwrap_err();
        assert!(err.to_string().contains("parse config JSON"));
        assert!(parse_json::<Sample>("{").is_err());
    }

    #[test]
    fn parses_decoded_json_value() {
        let value = serde_json::json!({ "name": "world", "tickMs": 300_000 });
        let parsed = parse_json_value::<Sample>(value).unwrap();
        assert_eq!(parsed.name, "world");
        assert_eq!(parsed.tick_ms, 300_000);
    }
}
