//! Constants, enums and serde models of the `PriceBook` schema.

use serde::{Deserialize, Serialize};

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
