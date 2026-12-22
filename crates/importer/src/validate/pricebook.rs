//! Validator for the offline `PriceBook` artifact (`data/pricebook.json`).

use std::cmp::Ordering;
use std::path::Path;

use anyhow::{Context, Result, bail};
use domain::pricebook::{
    ALLOWED_VERSIONS, APP_ID, COMPOSITE_KEY_SEPARATOR, CURRENCY, GAME, MAX_MARKET_HASH_NAME_LEN,
    MAX_PRICE_CENTS, MAX_VOLUME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook, PriceBookCoverage,
    PriceBookEntry, PriceHistory, SCHEMA_VERSION, classify_availability,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::pricebook::{SKINPORT_API_BASE, SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL};

/// Summary returned by `validate-pricebook` and embedded in CLI logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceBookValidationSummary {
    /// Total entries in the snapshotted book.
    pub total_entries: u64,
    /// Entries with live listing aggregates.
    pub live_listing: u64,
    /// Illiquid entries with only a suggested reference price.
    pub suggested_only: u64,
    /// Illiquid entries without any price reference.
    pub unavailable: u64,
    /// Entries with `quantity == 0`.
    pub illiquid_entries: u64,
    /// Entries with at least one history window.
    pub with_history: u64,
    /// RFC 3339 UTC timestamp embedded in the artifact.
    pub fetched_at: String,
    /// Source snapshot hash.
    pub snapshot_sha256: String,
}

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
    validate_header(book)?;
    validate_entry_order(&book.entries)?;
    for entry in &book.entries {
        validate_entry(entry)?;
    }
    let computed = PriceBookCoverage::compute(&book.entries);
    if book.coverage != computed {
        bail!(
            "coverage does not match entries: recorded {:?}, computed {:?}",
            book.coverage,
            computed
        );
    }
    let entry_count = u64::try_from(book.entries.len()).context("entry count exceeds u64")?;
    if book.source.items.row_count != entry_count {
        bail!(
            "source.items.row_count is {}, expected {entry_count} entries",
            book.source.items.row_count
        );
    }
    if book.source.history.row_count < computed.with_history {
        bail!(
            "source.history.row_count is {} but {} entries carry history",
            book.source.history.row_count,
            computed.with_history
        );
    }
    validate_coverage_totals(&computed)?;
    Ok(PriceBookValidationSummary {
        total_entries: computed.total_entries,
        live_listing: computed.live_listing,
        suggested_only: computed.suggested_only,
        unavailable: computed.unavailable,
        illiquid_entries: computed.illiquid_entries,
        with_history: computed.with_history,
        fetched_at: book.fetched_at.clone(),
        snapshot_sha256: book.source.snapshot_sha256.clone(),
    })
}

fn validate_header(book: &PriceBook) -> Result<()> {
    if book.schema_version != SCHEMA_VERSION {
        bail!(
            "pricebook schema_version is {}, expected {SCHEMA_VERSION}",
            book.schema_version
        );
    }
    if book.pricebook_version != PRICEBOOK_VERSION {
        bail!(
            "pricebook_version is `{}`, expected `{PRICEBOOK_VERSION}`",
            book.pricebook_version
        );
    }
    if book.game != GAME {
        bail!("game must be `{GAME}`, got `{}`", book.game);
    }
    if book.app_id != APP_ID {
        bail!("app_id must be {APP_ID}, got {}", book.app_id);
    }
    if book.currency != CURRENCY {
        bail!("currency must be {CURRENCY}, got `{}`", book.currency);
    }
    if book.price_unit != PRICE_UNIT {
        bail!("price_unit must be {PRICE_UNIT}, got `{}`", book.price_unit);
    }
    validate_utc_rfc3339(&book.fetched_at, "fetched_at")?;

    let source = &book.source;
    validate_nonempty(&source.name, "source.name")?;
    validate_nonempty(&source.attribution, "source.attribution")?;
    validate_nonempty(&source.caveats, "source.caveats")?;
    if source.base_url != SKINPORT_API_BASE {
        bail!(
            "source.base_url must be `{SKINPORT_API_BASE}`, got `{}`",
            source.base_url
        );
    }
    if source.items.url != SKINPORT_ITEMS_URL {
        bail!(
            "source.items.url must be `{SKINPORT_ITEMS_URL}`, got `{}`",
            source.items.url
        );
    }
    if source.history.url != SKINPORT_HISTORY_URL {
        bail!(
            "source.history.url must be `{SKINPORT_HISTORY_URL}`, got `{}`",
            source.history.url
        );
    }
    validate_sha256(&source.items.sha256, "source.items.sha256")?;
    validate_sha256(&source.history.sha256, "source.history.sha256")?;
    validate_sha256(&source.snapshot_sha256, "source.snapshot_sha256")?;
    if source.items.row_count == 0 {
        bail!("source.items.row_count must be greater than zero");
    }
    Ok(())
}

fn validate_entry_order(entries: &[PriceBookEntry]) -> Result<()> {
    for pair in entries.windows(2) {
        let previous = &pair[0];
        let next = &pair[1];
        let previous_key = (
            previous.market_hash_name.as_str(),
            previous.version.as_deref(),
        );
        let next_key = (next.market_hash_name.as_str(), next.version.as_deref());
        match previous_key.cmp(&next_key) {
            Ordering::Less => {}
            Ordering::Equal => bail!("duplicate composite key `{}`", next.composite_key()),
            Ordering::Greater => bail!(
                "entries are not sorted deterministically: `{}` precedes `{}`",
                previous.composite_key(),
                next.composite_key()
            ),
        }
    }
    Ok(())
}

fn validate_entry(entry: &PriceBookEntry) -> Result<()> {
    let key = entry.composite_key();
    validate_market_hash_name(&entry.market_hash_name, &key)?;
    if let Some(version) = &entry.version
        && !ALLOWED_VERSIONS.contains(&version.as_str())
    {
        bail!("entry `{key}` has unknown version `{version}`");
    }
    if entry.currency != CURRENCY {
        bail!(
            "entry `{key}` currency must be {CURRENCY}, got `{}`",
            entry.currency
        );
    }
    if entry.quantity < 0 {
        bail!("entry `{key}` has negative quantity {}", entry.quantity);
    }
    let quantity_limit = i64::try_from(MAX_VOLUME).context("MAX_VOLUME exceeds i64")?;
    if entry.quantity > quantity_limit {
        bail!(
            "entry `{key}` quantity {} exceeds {MAX_VOLUME}",
            entry.quantity
        );
    }
    if let Some(suggested) = entry.suggested_price_cents {
        validate_price(suggested, &format!("entry `{key}` suggested_price_cents"))?;
    }
    let expected_availability = classify_availability(entry.quantity, entry.suggested_price_cents);
    if entry.availability != expected_availability {
        bail!(
            "entry `{key}` availability is `{}`, expected `{}`",
            entry.availability.as_str(),
            expected_availability.as_str()
        );
    }
    let live_prices = [
        entry.min_price_cents,
        entry.median_price_cents,
        entry.mean_price_cents,
        entry.max_price_cents,
    ];
    if entry.quantity == 0 {
        if live_prices.iter().any(Option::is_some) {
            bail!("entry `{key}` has quantity 0 but carries live prices");
        }
    } else {
        if live_prices.iter().any(Option::is_none) {
            bail!("entry `{key}` has quantity > 0 but is missing live prices");
        }
        let min = entry
            .min_price_cents
            .context("min_price_cents missing after presence check")?;
        let median = entry
            .median_price_cents
            .context("median_price_cents missing after presence check")?;
        let mean = entry
            .mean_price_cents
            .context("mean_price_cents missing after presence check")?;
        let max = entry
            .max_price_cents
            .context("max_price_cents missing after presence check")?;
        for (value, label) in [
            (min, "min_price_cents"),
            (median, "median_price_cents"),
            (mean, "mean_price_cents"),
            (max, "max_price_cents"),
        ] {
            validate_price(value, &format!("entry `{key}` {label}"))?;
        }
        if !(min <= median && median <= max) {
            bail!("entry `{key}` min/median/max prices are not ordered ({min}/{median}/{max})");
        }
        if !(min <= mean && mean <= max) {
            bail!("entry `{key}` mean price {mean} is outside min/max ({min}/{max})");
        }
    }
    validate_utc_rfc3339(&entry.updated_at, &format!("entry `{key}` updated_at"))?;
    let updated = OffsetDateTime::parse(&entry.updated_at, &Rfc3339)
        .map_err(|err| anyhow::anyhow!("entry `{key}` updated_at is invalid: {err}"))?;
    if updated.unix_timestamp() <= 0 {
        bail!("entry `{key}` updated_at must be after the Unix epoch");
    }
    if let Some(history) = &entry.history {
        validate_history(history, &key)?;
    }
    Ok(())
}

fn validate_history(history: &PriceHistory, key: &str) -> Result<()> {
    if !history.has_any_window() {
        bail!("entry `{key}` history must be null when all windows are empty");
    }
    let windows = [
        ("last_24_hours", history.last_24_hours.as_ref()),
        ("last_7_days", history.last_7_days.as_ref()),
        ("last_30_days", history.last_30_days.as_ref()),
        ("last_90_days", history.last_90_days.as_ref()),
    ];
    for (label, window) in windows {
        let Some(window) = window else {
            continue;
        };
        if window.volume == 0 || window.volume > MAX_VOLUME {
            bail!(
                "entry `{key}` history `{label}` volume {} is outside 1..={MAX_VOLUME}",
                window.volume
            );
        }
        for (value, field) in [
            (window.min_cents, "min_cents"),
            (window.max_cents, "max_cents"),
            (window.avg_cents, "avg_cents"),
            (window.median_cents, "median_cents"),
        ] {
            validate_price(value, &format!("entry `{key}` history `{label}` {field}"))?;
        }
        if !(window.min_cents <= window.median_cents && window.median_cents <= window.max_cents) {
            bail!("entry `{key}` history `{label}` min/median/max are not ordered");
        }
        if !(window.min_cents <= window.avg_cents && window.avg_cents <= window.max_cents) {
            bail!("entry `{key}` history `{label}` avg is outside min/max");
        }
    }
    Ok(())
}

fn validate_coverage_totals(coverage: &PriceBookCoverage) -> Result<()> {
    if coverage.total_entries
        != coverage.live_listing + coverage.suggested_only + coverage.unavailable
    {
        bail!("coverage availability counts do not sum to total_entries");
    }
    if coverage.illiquid_entries != coverage.suggested_only + coverage.unavailable {
        bail!("coverage illiquid_entries must equal suggested_only + unavailable");
    }
    if coverage.with_history
        < coverage
            .with_24h_history
            .max(coverage.with_7d_history)
            .max(coverage.with_30d_history)
            .max(coverage.with_90d_history)
    {
        bail!("coverage history window counts exceed with_history");
    }
    Ok(())
}

fn validate_market_hash_name(name: &str, key: &str) -> Result<()> {
    if name.is_empty() || name.trim() != name {
        bail!("entry `{key}` has empty or padded market_hash_name");
    }
    if name.chars().count() > MAX_MARKET_HASH_NAME_LEN {
        bail!("entry `{key}` market_hash_name exceeds {MAX_MARKET_HASH_NAME_LEN} chars");
    }
    if name.contains(COMPOSITE_KEY_SEPARATOR) {
        bail!("entry `{key}` market_hash_name contains the composite key separator");
    }
    Ok(())
}

fn validate_price(value: i64, label: &str) -> Result<()> {
    if !(1..=MAX_PRICE_CENTS).contains(&value) {
        bail!("{label} must be in 1..={MAX_PRICE_CENTS} cents, got {value}");
    }
    Ok(())
}

fn validate_sha256(value: &str, label: &str) -> Result<()> {
    if value.len() != 64 || !value.chars().all(|ch| ch.is_ascii_hexdigit()) {
        bail!("{label} must be 64 hex characters");
    }
    Ok(())
}

fn validate_utc_rfc3339(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() || value.trim() != value {
        bail!("{label} must be a non-empty UTC RFC 3339 timestamp");
    }
    let parsed = OffsetDateTime::parse(value, &Rfc3339)
        .map_err(|err| anyhow::anyhow!("{label} must be an RFC 3339 timestamp: {err}"))?;
    if parsed.offset() != time::UtcOffset::UTC {
        bail!("{label} must be a UTC RFC 3339 timestamp");
    }
    Ok(())
}

fn validate_nonempty(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() {
        bail!("{label} must not be empty");
    }
    Ok(())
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
