//! Importer wrappers for the offline `PriceBook` artifact
//! (`data/pricebook.json`).
//!
//! The pure schema/source/invariant validator lives in
//! `domain::pricebook::validate_pricebook` (shared with server bootstrap);
//! this module adds filesystem loading and `anyhow` context for the CLI.

use std::path::Path;

use anyhow::{Context, Result};
use domain::pricebook::{PriceBook, validate_pricebook as validate_domain_pricebook};

pub use domain::pricebook::PriceBookValidationSummary;

/// Loads a `PriceBook` from an explicit JSON file path.
///
/// # Errors
///
/// Returns an error when the file cannot be read or JSON decoding fails.
pub fn load_pricebook_file(path: &Path) -> Result<PriceBook> {
    let raw = std::fs::read(path)
        .with_context(|| format!("failed to read pricebook `{}`", path.display()))?;
    serde_json::from_slice(&raw)
        .with_context(|| format!("failed to decode pricebook `{}`", path.display()))
}

/// Loads and validates `<data_dir>/pricebook.json`.
///
/// # Errors
///
/// Returns an error when the file cannot be read, does not decode or fails any
/// `PriceBook` invariant.
pub fn validate_pricebook_dir(data_dir: &Path) -> Result<PriceBookValidationSummary> {
    validate_pricebook_file(&data_dir.join("pricebook.json"))
}

/// Loads and validates an explicit `PriceBook` JSON file.
///
/// # Errors
///
/// Returns an error when the file cannot be read, does not decode or fails any
/// `PriceBook` invariant.
pub fn validate_pricebook_file(path: &Path) -> Result<PriceBookValidationSummary> {
    let book = load_pricebook_file(path)?;
    validate_pricebook(&book)
        .with_context(|| format!("pricebook `{}` failed validation", path.display()))
}

/// Validates schema, ordering, prices, history, coverage and source hashes.
///
/// # Errors
///
/// Returns the first violated `PriceBook` invariant with a descriptive message.
pub fn validate_pricebook(book: &PriceBook) -> Result<PriceBookValidationSummary> {
    validate_domain_pricebook(book).map_err(|err| anyhow::anyhow!("{err}"))
}

#[cfg(test)]
mod tests {
    use domain::pricebook::PriceBook;

    use super::validate_pricebook;

    #[test]
    fn rejects_wrong_schema_version() {
        let mut book = PriceBook {
            schema_version: 99,
            pricebook_version: String::new(),
            game: String::new(),
            app_id: 0,
            currency: String::new(),
            price_unit: String::new(),
            fetched_at: String::new(),
            source: domain::pricebook::PriceBookSource {
                name: String::new(),
                base_url: String::new(),
                items: domain::pricebook::SourceEndpoint {
                    url: String::new(),
                    sha256: String::new(),
                    row_count: 0,
                },
                history: domain::pricebook::SourceEndpoint {
                    url: String::new(),
                    sha256: String::new(),
                    row_count: 0,
                },
                snapshot_sha256: String::new(),
                attribution: String::new(),
                caveats: String::new(),
            },
            coverage: domain::pricebook::PriceBookCoverage {
                total_entries: 0,
                live_listing: 0,
                suggested_only: 0,
                unavailable: 0,
                illiquid_entries: 0,
                with_history: 0,
                with_24h_history: 0,
                with_7d_history: 0,
                with_30d_history: 0,
                with_90d_history: 0,
            },
            entries: Vec::new(),
        };
        let err = validate_pricebook(&book).unwrap_err();
        assert!(err.to_string().contains("schema_version"));
        book.schema_version = domain::pricebook::SCHEMA_VERSION;
        let err = validate_pricebook(&book).unwrap_err();
        assert!(err.to_string().contains("pricebook_version"));
    }
}
