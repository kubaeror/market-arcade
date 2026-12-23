//! `GET /api/market-data/status` DTOs.

use domain::pricebook::{PriceBookCoverage, PriceBookSource};
use serde::Serialize;

/// Public provenance metadata from the loaded `PriceBook` artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PriceBookSourceDto {
    /// Source display name.
    pub name: String,
    /// Source API base URL.
    pub base_url: String,
    /// Attribution text.
    pub attribution: String,
    /// Caveats about what the reference prices represent.
    pub caveats: String,
}

impl From<&PriceBookSource> for PriceBookSourceDto {
    fn from(source: &PriceBookSource) -> Self {
        Self {
            name: source.name.clone(),
            base_url: source.base_url.clone(),
            attribution: source.attribution.clone(),
            caveats: source.caveats.clone(),
        }
    }
}

/// Book-level and mapping entry counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PriceBookEntryCountsDto {
    /// Total `PriceBook` entries.
    pub total: u64,
    /// Live-listing entries.
    pub live_listing: u64,
    /// Illiquid suggested-only entries.
    pub suggested_only: u64,
    /// Illiquid unavailable entries.
    pub unavailable: u64,
    /// Entries with `quantity == 0`.
    pub illiquid: u64,
    /// Entries with at least one history window.
    pub with_history: u64,
    /// Catalog SKUs considered during the last application.
    pub catalog_skus: u64,
    /// Catalog SKUs with a `market_hash_name`.
    pub mapped_skus: u64,
    /// Catalog SKUs resolving to a `PriceBook` row.
    pub resolved_entries: u64,
    /// Catalog SKUs whose live median reference was applied.
    pub applied_live: u64,
}

impl PriceBookEntryCountsDto {
    /// Builds counts from coverage plus application counters.
    #[must_use]
    pub const fn from_coverage(
        coverage: PriceBookCoverage,
        catalog_skus: u64,
        mapped_skus: u64,
        resolved_entries: u64,
        applied_live: u64,
    ) -> Self {
        Self {
            total: coverage.total_entries,
            live_listing: coverage.live_listing,
            suggested_only: coverage.suggested_only,
            unavailable: coverage.unavailable,
            illiquid: coverage.illiquid_entries,
            with_history: coverage.with_history,
            catalog_skus,
            mapped_skus,
            resolved_entries,
            applied_live,
        }
    }
}

/// Fallback reason counters from the applied `PriceBook` mapping.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PriceBookFallbackCountsDto {
    /// Catalog SKUs without a `market_hash_name`.
    pub missing_market_hash_name: u64,
    /// Catalog SKUs without a matching composite-key row.
    pub missing_entry: u64,
    /// Rows classified `suggested_only` (suggested price ignored).
    pub suggested_only: u64,
    /// Rows classified `unavailable`.
    pub unavailable: u64,
    /// Live rows without a usable positive median.
    pub invalid_reference: u64,
    /// Sum of all fallback reasons.
    pub total: u64,
}

impl From<engine::market::PriceBookFallbackCounts> for PriceBookFallbackCountsDto {
    fn from(counts: engine::market::PriceBookFallbackCounts) -> Self {
        Self {
            missing_market_hash_name: counts.missing_market_hash_name,
            missing_entry: counts.missing_entry,
            suggested_only: counts.suggested_only,
            unavailable: counts.unavailable,
            invalid_reference: counts.invalid_reference,
            total: counts.total(),
        }
    }
}

/// Reference-source confidence counts from the applied mapping: live pricebook
/// medians versus retained catalog heuristic fallbacks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PriceBookConfidenceCountsDto {
    /// SKUs backed by a live `PriceBook` median.
    pub pricebook_live_median: u64,
    /// SKUs retaining the catalog heuristic/reference fallback.
    pub catalog_heuristic_fallback: u64,
}

/// Persisted virtual supply-tier counts from the applied `PriceBook` mapping
/// (tiers `0..=5` by active listing quantity; sum equals mapped SKUs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PriceBookSupplyTierCountsDto {
    /// Tier 0: `quantity == 0` / no live listing (finite floor supply).
    pub tier_0: u64,
    /// Tier 1: `1..=5` listings.
    pub tier_1: u64,
    /// Tier 2: `6..=20` listings.
    pub tier_2: u64,
    /// Tier 3: `21..=100` listings.
    pub tier_3: u64,
    /// Tier 4: `101..=500` listings.
    pub tier_4: u64,
    /// Tier 5: `501+` listings.
    pub tier_5: u64,
    /// Total mapped SKUs with a persisted supply tier.
    pub total: u64,
}

impl PriceBookSupplyTierCountsDto {
    /// Builds DTO counts from the persisted per-tier array.
    #[must_use]
    pub const fn from_counts(counts: [u64; engine::vault::SUPPLY_TIER_COUNT]) -> Self {
        let total = counts[0]
            .saturating_add(counts[1])
            .saturating_add(counts[2])
            .saturating_add(counts[3])
            .saturating_add(counts[4])
            .saturating_add(counts[5]);
        Self {
            tier_0: counts[0],
            tier_1: counts[1],
            tier_2: counts[2],
            tier_3: counts[3],
            tier_4: counts[4],
            tier_5: counts[5],
            total,
        }
    }
}

/// Backed executable Market Maker venue summary (large virtual-stock worlds).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarketMakerBackedStatusDto {
    /// Whether the backed venue is enabled in this world (large mode + flag).
    pub enabled: bool,
    /// Stable source tag (`backed_market_maker`).
    pub source: String,
    /// Whether the venue was seeded once.
    pub seeded: bool,
    /// Venue actor id when seeded.
    pub actor_id: Option<String>,
    /// Operational status (`unseeded`, `active`, `halted_drawdown`, …).
    pub status: String,
    /// Number of active quote SKUs.
    pub active_skus: usize,
    /// Number of open MM-owned resting orders.
    pub open_orders: usize,
    /// Available Market cash in cents.
    pub cash_cents: i64,
    /// Escrowed cash on open MM buy orders in cents.
    pub escrow_cash_cents: i64,
    /// Configured minimum cash reserve in cents.
    pub reserve_cents: i64,
    /// Marked inventory value in cents.
    pub inventory_value_cents: i64,
    /// Current inventory cost basis in cents.
    pub inventory_basis_cents: i64,
    /// Marked inventory plus open buy escrow in cents.
    pub exposure_cents: i64,
    /// Largest per-category inventory exposure in cents.
    pub category_max_exposure_cents: i64,
    /// Current drawdown from high-water equity in bps.
    pub drawdown_bps: i64,
    /// High-water equity in cents.
    pub high_water_equity_cents: i64,
    /// Current equity in cents.
    pub equity_cents: i64,
    /// Initial configured capital seeded once.
    pub initial_capital_cents: i64,
    /// Configured requote interval in ticks.
    pub requote_interval_ticks: u64,
    /// Configured quote TTL in ticks.
    pub quote_ttl_ticks: u64,
    /// Tick index of the last requote.
    pub last_requote_tick: u64,
}

/// Display-only indicative Market Maker configuration summary plus backed
/// executable venue status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarketMakerStatusDto {
    /// Whether indicative depth is exposed on Market detail/book reads.
    pub enabled: bool,
    /// Number of bid and ask levels per side.
    pub indicative_levels: u8,
    /// Always `false`: indicative depth is not executable.
    pub executable: bool,
    /// Stable source tag (`indicative_market_maker`).
    pub source: String,
    /// Backed executable venue summary (large virtual-stock worlds only).
    pub backed: MarketMakerBackedStatusDto,
}

/// Response body for `GET /api/market-data/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarketDataStatusResponse {
    /// World revision where the applied metadata was recorded.
    pub revision: u64,
    /// Stored deterministic world game time in milliseconds (used for
    /// `PriceBook` age/staleness; unaffected by wall-clock idle time).
    pub world_time_ms: i64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
    /// Whether `pricebook.json` was loaded and validated at boot.
    pub available: bool,
    /// Artifact filename looked up under `DATA_DIR`.
    pub filename: String,
    /// Loaded artifact's schema/format version, when available.
    pub loaded_version: Option<String>,
    /// SHA-256 of the loaded artifact bytes, when available.
    pub loaded_sha256: Option<String>,
    /// Source provenance metadata, when available.
    pub source: Option<PriceBookSourceDto>,
    /// Artifact `fetched_at` RFC 3339 timestamp (loaded or persisted applied).
    pub fetched_at: Option<String>,
    /// Applied `PriceBook` format version recorded in the world snapshot.
    pub applied_version: Option<String>,
    /// Applied artifact SHA-256 recorded in the world snapshot.
    pub applied_sha256: Option<String>,
    /// Applied artifact fetch timestamp recorded in the world snapshot.
    pub applied_fetched_at: Option<String>,
    /// Applied artifact schema version recorded in the world snapshot.
    pub applied_schema_version: Option<u32>,
    /// Whether the loaded artifact version/hash matches the world's applied one.
    pub up_to_date: bool,
    /// Coverage counters from the loaded (or applied) artifact.
    pub coverage: Option<PriceBookCoverage>,
    /// Entry and mapping counts.
    pub entry_counts: PriceBookEntryCountsDto,
    /// Fallback reason counts from the last application.
    pub fallback_counts: PriceBookFallbackCountsDto,
    /// Reference-source confidence counts (live median vs catalog fallback).
    pub confidence_counts: PriceBookConfidenceCountsDto,
    /// Persisted virtual supply-tier counts from the applied mapping.
    pub supply_tier_counts: PriceBookSupplyTierCountsDto,
    /// Game-time age of the applied (or loaded) `fetched_at` in seconds,
    /// measured against stored `world_time_ms`, when known.
    pub age_seconds: Option<i64>,
    /// Whether the applied/loaded `fetched_at` is older than
    /// `stale_after_seconds` in deterministic world game time.
    pub stale: bool,
    /// Staleness threshold in game-time seconds.
    pub stale_after_seconds: u64,
    /// Display-only indicative Market Maker summary (no per-SKU counts).
    pub market_maker: MarketMakerStatusDto,
}
