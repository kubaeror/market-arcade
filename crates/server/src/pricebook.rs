//! Optional offline `PriceBook` artifact loading for server bootstrap.
//!
//! The server reads and validates `data/pricebook.json` once at startup (and
//! operator reset reuses the already loaded in-memory artifact). It never
//! fetches market data over the network and never hot-reloads the file while
//! running. A missing file is valid and leaves heuristic pricing unchanged; a
//! present malformed/invalid file fails bootstrap closed.

use std::path::Path;

use domain::DomainError;
use domain::pricebook::{
    PriceBook, parse_pricebook, parse_utc_rfc3339_seconds, validate_pricebook,
};
use sha2::{Digest, Sha256};

/// Filename of the optional `PriceBook` artifact beneath `DATA_DIR`.
pub const PRICEBOOK_FILENAME: &str = "pricebook.json";
/// Age after which the loaded `PriceBook` snapshot is reported as stale by
/// `GET /api/market-data/status` (7 days).
pub const PRICEBOOK_STALE_AFTER_SECS: u64 = 7 * 24 * 60 * 60;

/// Validated `PriceBook` artifact loaded at server bootstrap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedPriceBook {
    /// Parsed and fully validated artifact.
    pub book: PriceBook,
    /// Lowercase SHA-256 of the raw artifact file bytes.
    pub sha256: String,
    /// Source `fetched_at` parsed to Unix seconds.
    pub fetched_at_secs: i64,
}

/// Loads and validates `<data_dir>/pricebook.json` when present.
///
/// Returns `Ok(None)` when the file does not exist. Any other filesystem,
/// decoding or validation failure is returned as [`DomainError`] so bootstrap
/// fails closed for a malformed artifact.
///
/// # Errors
///
/// Returns [`DomainError::Load`] when the file cannot be read or fails schema
/// or full `PriceBook` validation.
pub fn load_pricebook_data(data_dir: &Path) -> Result<Option<LoadedPriceBook>, DomainError> {
    let path = data_dir.join(PRICEBOOK_FILENAME);
    let raw = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(DomainError::Load {
                path: path.display().to_string(),
                message: source.to_string(),
            });
        }
    };
    let sha256 = hex_digest(&raw);
    let text = String::from_utf8(raw).map_err(|err| DomainError::Load {
        path: path.display().to_string(),
        message: format!("pricebook is not valid UTF-8: {err}"),
    })?;
    let book = parse_pricebook(&text).map_err(|err| DomainError::Load {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    validate_pricebook(&book).map_err(|err| DomainError::Load {
        path: path.display().to_string(),
        message: format!("pricebook validation failed: {err}"),
    })?;
    let fetched_at_secs =
        parse_utc_rfc3339_seconds(&book.fetched_at).ok_or_else(|| DomainError::Load {
            path: path.display().to_string(),
            message: "pricebook fetched_at is not a valid UTC RFC 3339 timestamp".to_string(),
        })?;
    Ok(Some(LoadedPriceBook {
        book,
        sha256,
        fetched_at_secs,
    }))
}

fn hex_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{PRICEBOOK_FILENAME, load_pricebook_data};
    use std::fs;

    #[test]
    fn missing_file_is_none_and_malformed_file_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(load_pricebook_data(dir.path()).expect("absent").is_none());
        fs::write(dir.path().join(PRICEBOOK_FILENAME), b"{}").expect("write");
        let err = load_pricebook_data(dir.path()).expect_err("malformed");
        assert!(err.to_string().contains("pricebook"), "{err}");
    }
}
