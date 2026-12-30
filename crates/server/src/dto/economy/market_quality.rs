//! Operator economy market quality, venue and supply/float DTOs.

use std::collections::BTreeMap;

use serde::Serialize;

/// One venue's retained public tape activity (plus aggregate settled Quiet value).
#[derive(Debug, Clone, Default, Serialize)]
pub struct EconomyVenueActivity {
    /// Number of fills/prints in the retained window.
    pub fills: u64,
    /// Total units traded.
    pub qty: u64,
    /// Gross notional in cents.
    pub volume_cents: i64,
    /// Fees in cents.
    pub fees_cents: i64,
}

/// Venue fill/volume aggregate.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyVenueActivityMetrics {
    /// Description of the retained tape window.
    pub window: &'static str,
    /// Total fills across all venues.
    pub total_fills: u64,
    /// Total volume across all venues in cents.
    pub total_volume_cents: i64,
    /// Per-venue activity keyed by canonical venue key.
    pub by_venue: BTreeMap<String, EconomyVenueActivity>,
}

/// Market coverage, spread, depth, volatility and index metrics.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyMarketQualityMetrics {
    /// Catalog SKU count.
    pub catalog_skus: usize,
    /// Tradable SKU count.
    pub tradable_skus: usize,
    /// Tradable-share coverage in bps.
    pub coverage_bps: i64,
    /// Materialized/touched per-SKU market states.
    pub touched_skus: usize,
    /// Touched SKUs with a last traded price.
    pub quoted_skus: usize,
    /// Touched SKUs with executable depth.
    pub executable_skus: usize,
    /// Executable order count across touched SKUs.
    pub order_count: usize,
    /// Aggregate executable bid depth units.
    pub bid_depth_units: u64,
    /// Aggregate executable ask depth units.
    pub ask_depth_units: u64,
    /// Average spread bps (regime sample).
    pub avg_spread_bps: i64,
    /// Median spread bps across executable touched SKUs.
    pub median_spread_bps: i64,
    /// Maximum spread bps across executable touched SKUs.
    pub max_spread_bps: i64,
    /// T40 derived volatility sample in bps.
    pub volatility_bps: i64,
    /// Regime depth score in bps.
    pub depth_score_bps: i64,
    /// Index value in micros (base `1_000_000`).
    pub index_value_micros: i64,
    /// 24h index change in bps.
    pub index_change_24h_bps: i64,
    /// 7d index change in bps.
    pub index_change_7d_bps: i64,
    /// Index breadth in bps.
    pub breadth_bps: i64,
    /// Regime label.
    pub regime: String,
}

/// Supply/float ledger summary.
#[derive(Debug, Clone, Serialize)]
pub struct EconomySupplyFloatMetrics {
    /// Ledger aggregate counters flattened.
    #[serde(flatten)]
    pub ledger: engine::inventory::SupplyLedgerSummary,
    /// Public float estimates retained.
    pub float_estimate_skus: usize,
    /// Sum of retained estimated float units.
    pub estimated_float_units: u64,
}
