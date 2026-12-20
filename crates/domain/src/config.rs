//! Environment-free JSON configuration loading.
//!
//! Later tasks ship catalog and content as JSON files under `data/`
//! (`catalog.json`, `content/config.json`, `content/quests.json`, …). Callers
//! pass explicit paths (typically rooted at the `DATA_DIR` the server was
//! given), never environment variables, so loading stays pure and testable.

use std::path::Path;

use serde::de::DeserializeOwned;

/// Errors produced while locating or decoding a JSON configuration file.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file could not be read (permissions, missing file, …).
    #[error("failed to read config file `{path}`: {source}")]
    Io {
        /// Path the caller asked to load.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The file was read but is not valid JSON for the requested type.
    #[error("failed to parse config file `{path}`: {source}")]
    Parse {
        /// Path the caller asked to load.
        path: String,
        /// Underlying serde error, including line/column context.
        #[source]
        source: serde_json::Error,
    },
}

impl Error {
    /// Wraps an I/O error with the offending path.
    #[must_use]
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }

    /// Wraps a JSON decoding error with the offending path.
    #[must_use]
    fn parse(path: &Path, source: serde_json::Error) -> Self {
        Self::Parse {
            path: path.display().to_string(),
            source,
        }
    }
}

/// Loads a JSON file and decodes it into `T`.
///
/// # Errors
///
/// Returns [`Error::Io`] when the file cannot be read and [`Error::Parse`]
/// when its contents do not decode into `T`.
pub fn load_json<T: DeserializeOwned>(path: impl AsRef<Path>) -> Result<T, Error> {
    let path = path.as_ref();
    let raw = std::fs::read_to_string(path).map_err(|source| Error::io(path, source))?;
    serde_json::from_str(&raw).map_err(|source| Error::parse(path, source))
}

/// Loads a JSON file when it exists, returning `None` for a missing file.
///
/// Used for optional config sections. Any other I/O error or an invalid file
/// still fails loudly.
///
/// # Errors
///
/// Returns [`Error::Io`] for non-`NotFound` read errors and [`Error::Parse`]
/// when the file does not decode into `T`.
pub fn load_json_if_exists<T: DeserializeOwned>(
    path: impl AsRef<Path>,
) -> Result<Option<T>, Error> {
    let path = path.as_ref();
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(Error::io(path, source)),
    };
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|source| Error::parse(path, source))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde::Deserialize;
    use tempfile::tempdir;

    use super::{load_json, load_json_if_exists};

    #[derive(Debug, Deserialize, PartialEq)]
    struct Sample {
        name: String,
        #[serde(rename = "tickMs")]
        tick_ms: u64,
    }

    #[test]
    fn loads_and_decodes_valid_json() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"name": "world", "tickMs": 300000}"#).unwrap();

        let parsed = load_json::<Sample>(&path).unwrap();
        assert_eq!(
            parsed,
            Sample {
                name: "world".to_string(),
                tick_ms: 300_000
            }
        );
    }

    #[test]
    fn missing_file_is_an_io_error() {
        let dir = tempdir().unwrap();
        let err = load_json::<Sample>(dir.path().join("nope.json")).unwrap_err();
        assert!(matches!(err, super::Error::Io { .. }));
    }

    #[test]
    fn malformed_json_is_a_parse_error() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("broken.json");
        fs::write(&path, r#"{"name": "world", "tickMs": "soon"}"#).unwrap();

        let err = load_json::<Sample>(&path).unwrap_err();
        assert!(matches!(err, super::Error::Parse { .. }));
    }

    #[test]
    fn optional_load_returns_none_for_missing_file() {
        let dir = tempdir().unwrap();
        let loaded = load_json_if_exists::<Sample>(dir.path().join("absent.json")).unwrap();
        assert_eq!(loaded, None);
    }

    #[test]
    fn optional_load_decodes_when_present() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("present.json");
        fs::write(&path, r#"{"name": "world", "tickMs": 300000}"#).unwrap();

        let loaded = load_json_if_exists::<Sample>(&path).unwrap();
        assert!(loaded.is_some());
    }
}
