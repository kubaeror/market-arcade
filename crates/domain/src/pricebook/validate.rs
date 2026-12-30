//! Pure `PriceBook` validation, timestamp parsing and private invariants.

use std::cmp::Ordering;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::error::DomainError;

use super::types::{
    ALLOWED_VERSIONS, APP_ID, COMPOSITE_KEY_SEPARATOR, CURRENCY, GAME, MAX_MARKET_HASH_NAME_LEN,
    MAX_PRICE_CENTS, MAX_VOLUME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook, PriceBookCoverage,
    PriceBookEntry, PriceBookValidationSummary, PriceHistory, SCHEMA_VERSION, SKINPORT_API_BASE,
    SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL, classify_availability,
};

macro_rules! pricebook_invalid {
    ($($arg:tt)*) => {
        return Err(DomainError::Validation(format!($($arg)*)))
    };
}

/// Validates schema, ordering, prices, history, coverage and source hashes.
///
/// This is the pure shared validator used by the importer CLI and the server
/// bootstrap. It performs no I/O and never consults network or filesystem
/// state.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] describing the first violated
/// `PriceBook` invariant.
#[allow(clippy::too_many_lines)]
pub fn validate_pricebook(book: &PriceBook) -> Result<PriceBookValidationSummary, DomainError> {
    validate_pricebook_header(book)?;
    validate_pricebook_entry_order(&book.entries)?;
    for entry in &book.entries {
        validate_pricebook_entry(entry)?;
    }
    let computed = PriceBookCoverage::compute(&book.entries);
    if book.coverage != computed {
        pricebook_invalid!(
            "coverage does not match entries: recorded {:?}, computed {:?}",
            book.coverage,
            computed
        );
    }
    let entry_count = u64::try_from(book.entries.len())
        .map_err(|_| DomainError::Validation("entry count exceeds u64".to_string()))?;
    if book.source.items.row_count != entry_count {
        pricebook_invalid!(
            "source.items.row_count is {}, expected {entry_count} entries",
            book.source.items.row_count
        );
    }
    if book.source.history.row_count < computed.with_history {
        pricebook_invalid!(
            "source.history.row_count is {} but {} entries carry history",
            book.source.history.row_count,
            computed.with_history
        );
    }
    validate_pricebook_coverage_totals(&computed)?;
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

/// Parses an RFC 3339 UTC timestamp to Unix seconds, returning `None` for
/// malformed, padded or non-UTC values.
#[must_use]
pub fn parse_utc_rfc3339_seconds(value: &str) -> Option<i64> {
    if value.trim().is_empty() || value.trim() != value {
        return None;
    }
    let parsed = OffsetDateTime::parse(value, &Rfc3339).ok()?;
    (parsed.offset() == time::UtcOffset::UTC).then(|| parsed.unix_timestamp())
}

fn validate_pricebook_header(book: &PriceBook) -> Result<(), DomainError> {
    if book.schema_version != SCHEMA_VERSION {
        pricebook_invalid!(
            "pricebook schema_version is {}, expected {SCHEMA_VERSION}",
            book.schema_version
        );
    }
    if book.pricebook_version != PRICEBOOK_VERSION {
        pricebook_invalid!(
            "pricebook_version is `{}`, expected `{PRICEBOOK_VERSION}`",
            book.pricebook_version
        );
    }
    if book.game != GAME {
        pricebook_invalid!("game must be `{GAME}`, got `{}`", book.game);
    }
    if book.app_id != APP_ID {
        pricebook_invalid!("app_id must be {APP_ID}, got {}", book.app_id);
    }
    if book.currency != CURRENCY {
        pricebook_invalid!("currency must be {CURRENCY}, got `{}`", book.currency);
    }
    if book.price_unit != PRICE_UNIT {
        pricebook_invalid!("price_unit must be {PRICE_UNIT}, got `{}`", book.price_unit);
    }
    validate_pricebook_timestamp(&book.fetched_at, "fetched_at")?;

    let source = &book.source;
    validate_pricebook_nonempty(&source.name, "source.name")?;
    validate_pricebook_nonempty(&source.attribution, "source.attribution")?;
    validate_pricebook_nonempty(&source.caveats, "source.caveats")?;
    if source.base_url != SKINPORT_API_BASE {
        pricebook_invalid!(
            "source.base_url must be `{SKINPORT_API_BASE}`, got `{}`",
            source.base_url
        );
    }
    if source.items.url != SKINPORT_ITEMS_URL {
        pricebook_invalid!(
            "source.items.url must be `{SKINPORT_ITEMS_URL}`, got `{}`",
            source.items.url
        );
    }
    if source.history.url != SKINPORT_HISTORY_URL {
        pricebook_invalid!(
            "source.history.url must be `{SKINPORT_HISTORY_URL}`, got `{}`",
            source.history.url
        );
    }
    validate_pricebook_sha256(&source.items.sha256, "source.items.sha256")?;
    validate_pricebook_sha256(&source.history.sha256, "source.history.sha256")?;
    validate_pricebook_sha256(&source.snapshot_sha256, "source.snapshot_sha256")?;
    if source.items.row_count == 0 {
        pricebook_invalid!("source.items.row_count must be greater than zero");
    }
    Ok(())
}

fn validate_pricebook_entry_order(entries: &[PriceBookEntry]) -> Result<(), DomainError> {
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
            Ordering::Equal => {
                pricebook_invalid!("duplicate composite key `{}`", next.composite_key());
            }
            Ordering::Greater => {
                pricebook_invalid!(
                    "entries are not sorted deterministically: `{}` precedes `{}`",
                    previous.composite_key(),
                    next.composite_key()
                );
            }
        }
    }
    Ok(())
}

fn validate_pricebook_entry(entry: &PriceBookEntry) -> Result<(), DomainError> {
    let key = entry.composite_key();
    validate_pricebook_market_hash_name(&entry.market_hash_name, &key)?;
    if let Some(version) = &entry.version
        && !ALLOWED_VERSIONS.contains(&version.as_str())
    {
        pricebook_invalid!("entry `{key}` has unknown version `{version}`");
    }
    if entry.currency != CURRENCY {
        pricebook_invalid!(
            "entry `{key}` currency must be {CURRENCY}, got `{}`",
            entry.currency
        );
    }
    if entry.quantity < 0 {
        pricebook_invalid!("entry `{key}` has negative quantity {}", entry.quantity);
    }
    let quantity_limit = i64::try_from(MAX_VOLUME)
        .map_err(|_| DomainError::Validation("MAX_VOLUME exceeds i64".to_string()))?;
    if entry.quantity > quantity_limit {
        pricebook_invalid!(
            "entry `{key}` quantity {} exceeds {MAX_VOLUME}",
            entry.quantity
        );
    }
    if let Some(suggested) = entry.suggested_price_cents {
        validate_pricebook_price(suggested, &format!("entry `{key}` suggested_price_cents"))?;
    }
    let expected_availability = classify_availability(entry.quantity, entry.suggested_price_cents);
    if entry.availability != expected_availability {
        pricebook_invalid!(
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
            pricebook_invalid!("entry `{key}` has quantity 0 but carries live prices");
        }
    } else {
        if live_prices.iter().any(Option::is_none) {
            pricebook_invalid!("entry `{key}` has quantity > 0 but is missing live prices");
        }
        let (Some(min), Some(median), Some(mean), Some(max)) = (
            entry.min_price_cents,
            entry.median_price_cents,
            entry.mean_price_cents,
            entry.max_price_cents,
        ) else {
            pricebook_invalid!("entry `{key}` live prices missing after presence check");
        };
        for (value, label) in [
            (min, "min_price_cents"),
            (median, "median_price_cents"),
            (mean, "mean_price_cents"),
            (max, "max_price_cents"),
        ] {
            validate_pricebook_price(value, &format!("entry `{key}` {label}"))?;
        }
        if !(min <= median && median <= max) {
            pricebook_invalid!(
                "entry `{key}` min/median/max prices are not ordered ({min}/{median}/{max})"
            );
        }
        if !(min <= mean && mean <= max) {
            pricebook_invalid!("entry `{key}` mean price {mean} is outside min/max ({min}/{max})");
        }
    }
    validate_pricebook_timestamp(&entry.updated_at, &format!("entry `{key}` updated_at"))?;
    let updated = OffsetDateTime::parse(&entry.updated_at, &Rfc3339).map_err(|err| {
        DomainError::Validation(format!("entry `{key}` updated_at is invalid: {err}"))
    })?;
    if updated.unix_timestamp() <= 0 {
        pricebook_invalid!("entry `{key}` updated_at must be after the Unix epoch");
    }
    if let Some(history) = &entry.history {
        validate_pricebook_history(history, &key)?;
    }
    Ok(())
}

fn validate_pricebook_history(history: &PriceHistory, key: &str) -> Result<(), DomainError> {
    if !history.has_any_window() {
        pricebook_invalid!("entry `{key}` history must be null when all windows are empty");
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
            pricebook_invalid!(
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
            validate_pricebook_price(value, &format!("entry `{key}` history `{label}` {field}"))?;
        }
        if !(window.min_cents <= window.median_cents && window.median_cents <= window.max_cents) {
            pricebook_invalid!("entry `{key}` history `{label}` min/median/max are not ordered");
        }
        if !(window.min_cents <= window.avg_cents && window.avg_cents <= window.max_cents) {
            pricebook_invalid!("entry `{key}` history `{label}` avg is outside min/max");
        }
    }
    Ok(())
}

fn validate_pricebook_coverage_totals(coverage: &PriceBookCoverage) -> Result<(), DomainError> {
    if coverage.total_entries
        != coverage.live_listing + coverage.suggested_only + coverage.unavailable
    {
        pricebook_invalid!("coverage availability counts do not sum to total_entries");
    }
    if coverage.illiquid_entries != coverage.suggested_only + coverage.unavailable {
        pricebook_invalid!("coverage illiquid_entries must equal suggested_only + unavailable");
    }
    if coverage.with_history
        < coverage
            .with_24h_history
            .max(coverage.with_7d_history)
            .max(coverage.with_30d_history)
            .max(coverage.with_90d_history)
    {
        pricebook_invalid!("coverage history window counts exceed with_history");
    }
    Ok(())
}

fn validate_pricebook_market_hash_name(name: &str, key: &str) -> Result<(), DomainError> {
    if name.is_empty() || name.trim() != name {
        pricebook_invalid!("entry `{key}` has empty or padded market_hash_name");
    }
    if name.chars().count() > MAX_MARKET_HASH_NAME_LEN {
        pricebook_invalid!(
            "entry `{key}` market_hash_name exceeds {MAX_MARKET_HASH_NAME_LEN} chars"
        );
    }
    if name.contains(COMPOSITE_KEY_SEPARATOR) {
        pricebook_invalid!("entry `{key}` market_hash_name contains the composite key separator");
    }
    Ok(())
}

fn validate_pricebook_price(value: i64, label: &str) -> Result<(), DomainError> {
    if !(1..=MAX_PRICE_CENTS).contains(&value) {
        pricebook_invalid!("{label} must be in 1..={MAX_PRICE_CENTS} cents, got {value}");
    }
    Ok(())
}

fn validate_pricebook_sha256(value: &str, label: &str) -> Result<(), DomainError> {
    if value.len() != 64 || !value.chars().all(|ch| ch.is_ascii_hexdigit()) {
        pricebook_invalid!("{label} must be 64 hex characters");
    }
    Ok(())
}

fn validate_pricebook_timestamp(value: &str, label: &str) -> Result<(), DomainError> {
    if value.trim().is_empty() || value.trim() != value {
        pricebook_invalid!("{label} must be a non-empty UTC RFC 3339 timestamp");
    }
    let parsed = OffsetDateTime::parse(value, &Rfc3339).map_err(|err| {
        DomainError::Validation(format!("{label} must be an RFC 3339 timestamp: {err}"))
    })?;
    if parsed.offset() != time::UtcOffset::UTC {
        pricebook_invalid!("{label} must be a UTC RFC 3339 timestamp");
    }
    Ok(())
}

fn validate_pricebook_nonempty(value: &str, label: &str) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        pricebook_invalid!("{label} must not be empty");
    }
    Ok(())
}
