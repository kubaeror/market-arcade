//! Serializable offline `PriceBook` schema (`data/pricebook.json`).
//!
//! The `PriceBook` is a deterministic, versioned snapshot of public market
//! aggregates keyed by `(market_hash_name, version)`. It is built only by the
//! `vault730-importer` CLI (never fetched by runtime servers) and stores every
//! price as integer USD cents. Missing or illiquid values stay explicit
//! (`null` plus the [`Availability`] classification) instead of being replaced
//! with zero or invented prices.

mod types;
mod validate;

use serde_json::Value;

use crate::error::DomainError;

pub use types::{
    ALLOWED_VERSIONS, APP_ID, Availability, COMPOSITE_KEY_SEPARATOR, CURRENCY, GAME, HistoryWindow,
    MAX_MARKET_HASH_NAME_LEN, MAX_PRICE_CENTS, MAX_VOLUME, PRICE_UNIT, PRICEBOOK_VERSION,
    PriceBook, PriceBookCoverage, PriceBookEntry, PriceBookSource, PriceBookValidationSummary,
    PriceHistory, SCHEMA_VERSION, SKINPORT_API_BASE, SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL,
    SourceEndpoint, classify_availability, composite_key,
};
pub use validate::{parse_utc_rfc3339_seconds, validate_pricebook};

/// Parses `PriceBook` JSON text without performing any I/O.
///
/// Only decoding and the schema version check happen here; full invariants are
/// verified by [`validate_pricebook`].
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when JSON decoding fails or
/// [`DomainError::UnsupportedSchema`] for a different schema version.
pub fn parse_pricebook(json: &str) -> Result<PriceBook, DomainError> {
    let value: Value = serde_json::from_str(json)
        .map_err(|source| DomainError::Validation(format!("invalid pricebook JSON: {source}")))?;
    parse_pricebook_value(value)
}

/// Parses a decoded JSON value into a [`PriceBook`] without performing I/O.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the value does not match the
/// schema or [`DomainError::UnsupportedSchema`] for an unsupported version.
pub fn parse_pricebook_value(value: Value) -> Result<PriceBook, DomainError> {
    let book: PriceBook = serde_json::from_value(value)
        .map_err(|source| DomainError::Validation(format!("invalid pricebook JSON: {source}")))?;
    if book.schema_version != SCHEMA_VERSION {
        return Err(DomainError::UnsupportedSchema {
            found: book.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    Ok(book)
}

#[cfg(test)]
mod tests {
    use super::{
        ALLOWED_VERSIONS, APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PRICEBOOK_VERSION,
        PriceBook, PriceBookCoverage, PriceBookCoverage as Coverage, PriceBookEntry,
        PriceBookSource, PriceHistory, SCHEMA_VERSION, SourceEndpoint, classify_availability,
        composite_key,
    };

    fn sample_entry(
        name: &str,
        version: Option<&str>,
        quantity: i64,
        availability: Availability,
    ) -> PriceBookEntry {
        let suggested = if availability == Availability::Unavailable {
            None
        } else {
            Some(100)
        };
        let live = availability == Availability::LiveListing;
        PriceBookEntry {
            market_hash_name: name.to_owned(),
            version: version.map(str::to_owned),
            currency: CURRENCY.to_owned(),
            quantity,
            availability,
            suggested_price_cents: suggested,
            min_price_cents: live.then_some(90),
            median_price_cents: live.then_some(100),
            mean_price_cents: live.then_some(110),
            max_price_cents: live.then_some(120),
            updated_at: "2026-12-22T00:00:00Z".to_owned(),
            history: None,
        }
    }

    fn sample_book(entries: Vec<PriceBookEntry>) -> PriceBook {
        let coverage = PriceBookCoverage::compute(&entries);
        PriceBook {
            schema_version: SCHEMA_VERSION,
            pricebook_version: PRICEBOOK_VERSION.to_owned(),
            game: GAME.to_owned(),
            app_id: APP_ID,
            currency: CURRENCY.to_owned(),
            price_unit: PRICE_UNIT.to_owned(),
            fetched_at: "2026-12-22T00:00:00Z".to_owned(),
            source: PriceBookSource {
                name: "Skinport public API".to_owned(),
                base_url: "https://api.skinport.com/v1".to_owned(),
                items: SourceEndpoint {
                    url: "https://api.skinport.com/v1/items".to_owned(),
                    sha256: "a".repeat(64),
                    row_count: entries.len() as u64,
                },
                history: SourceEndpoint {
                    url: "https://api.skinport.com/v1/sales/history".to_owned(),
                    sha256: "b".repeat(64),
                    row_count: 0,
                },
                snapshot_sha256: "c".repeat(64),
                attribution: "attribution".to_owned(),
                caveats: "caveats".to_owned(),
            },
            coverage,
            entries,
        }
    }

    #[test]
    fn composite_key_uses_unit_separator_and_distinguishes_versions() {
        let plain = composite_key("AK-47 | Redline (Field-Tested)", None);
        let ruby = composite_key("AK-47 | Redline (Field-Tested)", Some("Ruby"));
        assert_eq!(plain, "AK-47 | Redline (Field-Tested)\u{1f}");
        assert_eq!(ruby, "AK-47 | Redline (Field-Tested)\u{1f}Ruby");
        assert_ne!(plain, ruby);
        assert_eq!(ALLOWED_VERSIONS.len(), 8);
    }

    #[test]
    fn availability_classification_is_explicit_for_zero_quantity() {
        assert_eq!(
            classify_availability(5, Some(100)),
            Availability::LiveListing
        );
        assert_eq!(
            classify_availability(0, Some(100)),
            Availability::SuggestedOnly
        );
        assert_eq!(classify_availability(0, None), Availability::Unavailable);
        assert_eq!(Availability::SuggestedOnly.as_str(), "suggested_only");
        assert!(Availability::SuggestedOnly.is_illiquid());
        assert!(!Availability::LiveListing.is_illiquid());
    }

    #[test]
    fn lookup_binary_searches_composite_keys() {
        let mut entries = vec![
            sample_entry("A", None, 1, Availability::LiveListing),
            sample_entry("B", Some("Ruby"), 0, Availability::SuggestedOnly),
            sample_entry("B", Some("Sapphire"), 0, Availability::Unavailable),
        ];
        entries.sort_by(|a, b| {
            (a.market_hash_name.as_str(), a.version.as_deref())
                .cmp(&(b.market_hash_name.as_str(), b.version.as_deref()))
        });
        let book = sample_book(entries);
        assert!(book.contains("A", None));
        assert!(!book.contains("A", Some("Ruby")));
        let ruby = book.entry("B", Some("Ruby")).expect("ruby entry");
        assert_eq!(ruby.availability, Availability::SuggestedOnly);
        assert_eq!(ruby.composite_key(), "B\u{1f}Ruby");
        assert!(book.entry("B", Some("Emerald")).is_none());
    }

    #[test]
    fn coverage_counts_history_windows() {
        let mut entry = sample_entry("A", None, 2, Availability::LiveListing);
        entry.history = Some(PriceHistory {
            last_24_hours: None,
            last_7_days: None,
            last_30_days: None,
            last_90_days: None,
        });
        let entries = vec![
            entry,
            sample_entry("B", None, 0, Availability::SuggestedOnly),
        ];
        let coverage = Coverage::compute(&entries);
        assert_eq!(coverage.total_entries, 2);
        assert_eq!(coverage.live_listing, 1);
        assert_eq!(coverage.suggested_only, 1);
        assert_eq!(coverage.unavailable, 0);
        assert_eq!(coverage.illiquid_entries, 1);
        assert_eq!(coverage.with_history, 1);
        assert_eq!(coverage.with_24h_history, 0);
    }

    #[test]
    fn parse_function_roundtrips_and_rejects_unknown_schema() {
        let book = sample_book(vec![sample_entry("A", None, 1, Availability::LiveListing)]);
        let json = serde_json::to_string(&book).unwrap();
        let parsed = super::parse_pricebook(&json).unwrap();
        assert_eq!(parsed, book);
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["schema_version"] = serde_json::json!(99);
        assert!(matches!(
            super::parse_pricebook_value(value).unwrap_err(),
            crate::error::DomainError::UnsupportedSchema { .. }
        ));
    }
}
