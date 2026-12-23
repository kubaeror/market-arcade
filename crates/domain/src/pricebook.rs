//! Serializable offline `PriceBook` schema (`data/pricebook.json`).
//!
//! The `PriceBook` is a deterministic, versioned snapshot of public market
//! aggregates keyed by `(market_hash_name, version)`. It is built only by the
//! `vault730-importer` CLI (never fetched by runtime servers) and stores every
//! price as integer USD cents. Missing or illiquid values stay explicit
//! (`null` plus the [`Availability`] classification) instead of being replaced
//! with zero or invented prices.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::error::DomainError;

/// Version of the JSON schema described by this module.
pub const SCHEMA_VERSION: u32 = 1;
/// Semantic version of the `PriceBook` artifact format.
pub const PRICEBOOK_VERSION: &str = "1.0.0";
/// Game described by the snapshot.
pub const GAME: &str = "Counter-Strike 2";
/// Steam application id requested from the market API.
pub const APP_ID: u32 = 730;
/// Supported currency; always `USD`.
pub const CURRENCY: &str = "USD";
/// Unit of every price field; always `usd_cents`.
pub const PRICE_UNIT: &str = "usd_cents";
/// Highest accepted single-item price in USD cents ($10,000,000).
pub const MAX_PRICE_CENTS: i64 = 1_000_000_000;
/// Highest accepted stack quantity or trade volume.
pub const MAX_VOLUME: u64 = 1_000_000_000;
/// Maximum accepted `market_hash_name` length in characters.
pub const MAX_MARKET_HASH_NAME_LEN: usize = 256;
/// Skinport public API base URL embedded in the source contract.
pub const SKINPORT_API_BASE: &str = "https://api.skinport.com/v1";
/// Skinport items endpoint URL embedded in the source contract.
pub const SKINPORT_ITEMS_URL: &str =
    "https://api.skinport.com/v1/items?app_id=730&currency=USD&tradable=0";
/// Skinport sales-history endpoint URL embedded in the source contract.
pub const SKINPORT_HISTORY_URL: &str =
    "https://api.skinport.com/v1/sales/history?app_id=730&currency=USD";
/// Separator between the market hash name and optional version in composite keys.
pub const COMPOSITE_KEY_SEPARATOR: char = '\u{1f}';
/// Phase labels accepted in the `version` field for phased finishes.
pub const ALLOWED_VERSIONS: [&str; 8] = [
    "Phase 1",
    "Phase 2",
    "Phase 3",
    "Phase 4",
    "Ruby",
    "Sapphire",
    "Black Pearl",
    "Emerald",
];

/// Availability classification derived from quantity and live price presence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    /// `quantity > 0` with live min/max/mean/median aggregates present.
    LiveListing,
    /// `quantity == 0`; only the non-live `suggested_price` reference exists.
    SuggestedOnly,
    /// `quantity == 0`; neither live aggregates nor a suggested price exist.
    Unavailable,
}

impl Availability {
    /// Stable JSON string for the classification.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LiveListing => "live_listing",
            Self::SuggestedOnly => "suggested_only",
            Self::Unavailable => "unavailable",
        }
    }

    /// Whether the entry has live listing aggregates.
    #[must_use]
    pub const fn is_live_listing(self) -> bool {
        matches!(self, Self::LiveListing)
    }

    /// Whether the entry is illiquid (`quantity == 0`).
    #[must_use]
    pub const fn is_illiquid(self) -> bool {
        !self.is_live_listing()
    }
}

/// Classifies an entry from its quantity and optional non-live suggested price.
///
/// Live aggregates are never consulted here: the validator separately enforces
/// that `LiveListing` entries have all four aggregates and that illiquid
/// entries have none.
#[must_use]
pub const fn classify_availability(
    quantity: i64,
    suggested_price_cents: Option<i64>,
) -> Availability {
    if quantity > 0 {
        Availability::LiveListing
    } else if suggested_price_cents.is_some() {
        Availability::SuggestedOnly
    } else {
        Availability::Unavailable
    }
}

/// Top-level `data/pricebook.json` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceBook {
    /// Schema version; currently [`SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Artifact format version; currently [`PRICEBOOK_VERSION`].
    pub pricebook_version: String,
    /// Game described by the snapshot.
    pub game: String,
    /// Steam application id (`730`).
    pub app_id: u32,
    /// Currency code; always `USD`.
    pub currency: String,
    /// Price unit; always `usd_cents`.
    pub price_unit: String,
    /// RFC 3339 UTC timestamp when the snapshot was assembled.
    pub fetched_at: String,
    /// Source endpoints, response hashes and attribution metadata.
    pub source: PriceBookSource,
    /// Entry classification and history coverage counts.
    pub coverage: PriceBookCoverage,
    /// Deterministic entries sorted by `(market_hash_name, version)`.
    pub entries: Vec<PriceBookEntry>,
}

/// Provenance and attribution metadata for the snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceBookSource {
    /// Source display name.
    pub name: String,
    /// API base URL.
    pub base_url: String,
    /// Item rows endpoint metadata.
    pub items: SourceEndpoint,
    /// Sales history endpoint metadata.
    pub history: SourceEndpoint,
    /// SHA-256 over the labelled raw response bodies.
    pub snapshot_sha256: String,
    /// Source attribution text.
    pub attribution: String,
    /// Caveats about what the prices do and do not represent.
    pub caveats: String,
}

/// Metadata for one raw source response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceEndpoint {
    /// Exact request URL.
    pub url: String,
    /// SHA-256 over the decompressed response body bytes.
    pub sha256: String,
    /// Number of rows in the source response.
    pub row_count: u64,
}

/// Coverage statistics computed from [`PriceBook::entries`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceBookCoverage {
    /// Total entries in the snapshot.
    pub total_entries: u64,
    /// Entries classified as `live_listing`.
    pub live_listing: u64,
    /// Entries classified as `suggested_only`.
    pub suggested_only: u64,
    /// Entries classified as `unavailable`.
    pub unavailable: u64,
    /// Entries with `quantity == 0` (`suggested_only + unavailable`).
    pub illiquid_entries: u64,
    /// Entries with at least one non-empty history window.
    pub with_history: u64,
    /// Entries with a 24-hour history window.
    pub with_24h_history: u64,
    /// Entries with a 7-day history window.
    pub with_7d_history: u64,
    /// Entries with a 30-day history window.
    pub with_30d_history: u64,
    /// Entries with a 90-day history window.
    pub with_90d_history: u64,
}

impl PriceBookCoverage {
    /// Computes coverage counts from an entry slice.
    #[must_use]
    pub fn compute(entries: &[PriceBookEntry]) -> Self {
        let mut coverage = Self {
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
        };
        for entry in entries {
            coverage.total_entries += 1;
            match entry.availability {
                Availability::LiveListing => coverage.live_listing += 1,
                Availability::SuggestedOnly => coverage.suggested_only += 1,
                Availability::Unavailable => coverage.unavailable += 1,
            }
            if entry.is_illiquid() {
                coverage.illiquid_entries += 1;
            }
            if let Some(history) = &entry.history {
                coverage.with_history += 1;
                if history.last_24_hours.is_some() {
                    coverage.with_24h_history += 1;
                }
                if history.last_7_days.is_some() {
                    coverage.with_7d_history += 1;
                }
                if history.last_30_days.is_some() {
                    coverage.with_30d_history += 1;
                }
                if history.last_90_days.is_some() {
                    coverage.with_90d_history += 1;
                }
            }
        }
        coverage
    }
}

/// One item row joined with its optional sales history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceBookEntry {
    /// Steam market hash name.
    pub market_hash_name: String,
    /// Phase label for phased finishes (`Phase 1`…`Phase 4`, `Ruby`, …), else `null`.
    pub version: Option<String>,
    /// Currency code; always `USD`.
    pub currency: String,
    /// Active listing quantity; `0` means illiquid.
    pub quantity: i64,
    /// Live listing / fallback classification.
    pub availability: Availability,
    /// Non-live suggested price reference in cents, when supplied.
    pub suggested_price_cents: Option<i64>,
    /// Lowest active listing price in cents, when live.
    pub min_price_cents: Option<i64>,
    /// Median active listing price in cents, when live.
    pub median_price_cents: Option<i64>,
    /// Mean active listing price in cents, when live.
    pub mean_price_cents: Option<i64>,
    /// Highest active listing price in cents, when live.
    pub max_price_cents: Option<i64>,
    /// RFC 3339 UTC timestamp of the source item update.
    pub updated_at: String,
    /// Aggregated sales history windows, when any window has volume.
    pub history: Option<PriceHistory>,
}

impl PriceBookEntry {
    /// Deterministic composite key for this entry.
    #[must_use]
    pub fn composite_key(&self) -> String {
        composite_key(&self.market_hash_name, self.version.as_deref())
    }

    /// Whether the entry is illiquid (`quantity == 0`).
    #[must_use]
    pub const fn is_illiquid(&self) -> bool {
        self.quantity == 0
    }
}

/// Aggregated sales history for an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceHistory {
    /// Aggregates over the last 24 hours, when volume was recorded.
    pub last_24_hours: Option<HistoryWindow>,
    /// Aggregates over the last 7 days, when volume was recorded.
    pub last_7_days: Option<HistoryWindow>,
    /// Aggregates over the last 30 days, when volume was recorded.
    pub last_30_days: Option<HistoryWindow>,
    /// Aggregates over the last 90 days, when volume was recorded.
    pub last_90_days: Option<HistoryWindow>,
}

impl PriceHistory {
    /// Whether at least one window has recorded volume.
    #[must_use]
    pub const fn has_any_window(&self) -> bool {
        self.last_24_hours.is_some()
            || self.last_7_days.is_some()
            || self.last_30_days.is_some()
            || self.last_90_days.is_some()
    }
}

/// Aggregated prices and volume for one history window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryWindow {
    /// Minimum sale price in cents.
    pub min_cents: i64,
    /// Maximum sale price in cents.
    pub max_cents: i64,
    /// Average sale price in cents.
    pub avg_cents: i64,
    /// Median sale price in cents.
    pub median_cents: i64,
    /// Number of recorded sales; always greater than zero.
    pub volume: u64,
}

/// Builds a deterministic composite key from `market_hash_name` and `version`.
///
/// `None` versions end with the separator only, so a `null` version can never
/// collide with a named phase.
#[must_use]
pub fn composite_key(market_hash_name: &str, version: Option<&str>) -> String {
    match version {
        Some(version) => format!("{market_hash_name}{COMPOSITE_KEY_SEPARATOR}{version}"),
        None => format!("{market_hash_name}{COMPOSITE_KEY_SEPARATOR}"),
    }
}

impl PriceBook {
    /// Finds an entry by its composite key `(market_hash_name, version)`.
    #[must_use]
    pub fn entry(&self, market_hash_name: &str, version: Option<&str>) -> Option<&PriceBookEntry> {
        let target = (market_hash_name, version);
        self.entries
            .binary_search_by(|entry| {
                (entry.market_hash_name.as_str(), entry.version.as_deref()).cmp(&target)
            })
            .ok()
            .map(|index| &self.entries[index])
    }

    /// Whether a specific item variant is present.
    #[must_use]
    pub fn contains(&self, market_hash_name: &str, version: Option<&str>) -> bool {
        self.entry(market_hash_name, version).is_some()
    }
}

/// Summary returned by the pure `PriceBook` validator.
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
