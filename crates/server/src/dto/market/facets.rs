//! Market facet and order-profile DTOs.

use serde::Serialize;

use super::rfq::MarketRfqConfigView;
use super::stream::MarketStreamConfigView;

/// One catalog facet count option.
#[derive(Debug, Clone, Serialize)]
pub struct FacetCategory {
    /// Category id used by filters.
    pub id: String,
    /// Display name.
    pub name: String,
    /// URL-safe slug.
    pub slug: String,
    /// Display order.
    pub order: u32,
    /// Number of SKUs in this category.
    pub count: usize,
}

/// One rarity facet option.
#[derive(Debug, Clone, Serialize)]
pub struct FacetRarity {
    /// Rarity id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `#rrggbb` color.
    pub color: String,
    /// Sort tier.
    pub tier: i64,
    /// Number of SKUs with this rarity.
    pub count: usize,
}

/// Generic id/name/count facet option.
#[derive(Debug, Clone, Serialize)]
pub struct FacetOptionCount {
    /// Filter id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Number of SKUs matching this option.
    pub count: usize,
}

/// Response for `GET /api/market/facets`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketFacetsResponse {
    /// Category options in display order.
    pub categories: Vec<FacetCategory>,
    /// Rarity options.
    pub rarities: Vec<FacetRarity>,
    /// Collection options.
    pub collections: Vec<FacetOptionCount>,
    /// Wear options (`fn`, `mw`, `ft`, `ww`, `bs`).
    pub wears: Vec<FacetOptionCount>,
    /// Edition options (`normal`, `stattrak`, `souvenir`).
    pub editions: Vec<FacetOptionCount>,
    /// Sticker type options (`sticker_type:<id>` tags), sorted by count then id.
    pub sticker_types: Vec<FacetOptionCount>,
    /// Sticker effect options (`effect:<id>` tags), sorted by count then id.
    pub sticker_effects: Vec<FacetOptionCount>,
    /// Sticker tournament options (`tournament:<id>` tags), sorted by count then id.
    pub tournaments: Vec<FacetOptionCount>,
    /// Sticker team options (`team:<id>` tags), sorted by count then id.
    pub teams: Vec<FacetOptionCount>,
    /// Total SKUs in the loaded catalog.
    pub total_skus: usize,
    /// Catalog semantic version.
    pub catalog_version: String,
}

/// Response for `GET /api/market/order-profile` (T38/T39 feature flags,
/// fee/friction config and selected trade-hold profile).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize)]
pub struct MarketOrderProfileResponse {
    /// Advanced order kinds/fee schedule enabled.
    pub advanced_orders_enabled: bool,
    /// Pegged/relative quote orders enabled.
    pub pegged_orders_enabled: bool,
    /// Stop/stop-limit orders enabled.
    pub stop_orders_enabled: bool,
    /// Trailing stops enabled.
    pub trailing_stop_enabled: bool,
    /// Maker fee rate in bps.
    pub maker_fee_bps: u64,
    /// Taker fee rate in bps.
    pub taker_fee_bps: u64,
    /// Maker rebate rate in bps.
    pub maker_rebate_bps: u64,
    /// Base submission latency in ticks.
    pub latency_ticks: u32,
    /// Maximum submission latency in ticks.
    pub max_latency_ticks: u32,
    /// Maximum open working orders per account.
    pub max_working_orders_per_agent: u16,
    /// Maximum pending queue depth per price level.
    pub max_queue_depth_per_level: u32,
    /// Pending queue TTL in ticks.
    pub queue_ttl_ticks: u32,
    /// Selected trade-hold profile id.
    pub trade_hold_profile: String,
    /// Selected trade-hold duration in game milliseconds.
    pub trade_hold_ms: u64,
    /// Maximum pegged offset in bps.
    pub max_pegged_offset_bps: u64,
    /// Maximum stop slippage in bps.
    pub max_stop_slippage_bps: u64,
    /// Trigger evaluation interval in ticks.
    pub trigger_check_interval_ticks: u64,
    /// RFQ/dark-pool feature flag (T39).
    pub rfq_enabled: bool,
    /// Streaming order-book feature flag (T39).
    pub stream_enabled: bool,
    /// RFQ caps for clients (T39).
    pub rfq: MarketRfqConfigView,
    /// Stream caps for clients (T39).
    pub stream: MarketStreamConfigView,
}
