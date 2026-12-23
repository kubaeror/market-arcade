//! Compact Screener query DTOs and cached read-model row shape.

use serde::Serialize;

/// One compact Screener row joining market quote, analyst consensus and Vault
/// intake state for a SKU. Internal sort keys are skipped from the JSON body.
#[derive(Debug, Clone, Serialize)]
pub struct ScreenerRow {
    /// SKU id.
    pub sku: String,
    /// Display name.
    pub name: String,
    /// Image filename under `/images/`.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity color (`#rrggbb`).
    pub rarity_color: String,
    /// Effective price: best ask if present, otherwise reference price.
    pub price_cents: Option<i64>,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Best ask discount versus reference in bps (positive = cheaper).
    pub discount_vs_reference_bps: Option<i64>,
    /// Spread in bps of mid.
    pub spread_bps: Option<i64>,
    /// 24h price change in bps.
    pub change_24h_bps: Option<i64>,
    /// 7d price change in bps.
    pub change_7d_bps: Option<i64>,
    /// 24h gross volume in cents.
    pub volume_24h_gross_cents: i64,
    /// Market demand label (`heating`, `steady`, `cooling`).
    pub demand_label: String,
    /// Market demand score in bps.
    pub demand_score_bps: i64,
    /// FVM confidence in bps.
    pub confidence_bps: i64,
    /// Effective Vault intake state.
    pub intake_state: String,
    /// Vault demand label.
    pub vault_demand_label: Option<String>,
    /// Analyst consensus median 7-day target in cents.
    pub consensus_median_target_cents: Option<i64>,
    /// Analyst consensus expected change in bps.
    pub consensus_expected_change_bps: Option<i64>,
    /// Share of bullish analysts in bps.
    pub consensus_bullish_bps: Option<i64>,
    /// Analyst consensus confidence in bps.
    pub consensus_confidence_bps: Option<i64>,
    /// Analyst consensus low target in cents.
    pub consensus_low_target_cents: Option<i64>,
    /// Analyst consensus high target in cents.
    pub consensus_high_target_cents: Option<i64>,
    /// Best ask in cents (internal sort key, not serialized).
    #[serde(skip_serializing)]
    pub best_ask_cents: Option<i64>,
    /// 24h volume in units (internal `top_volume` tie-break, not serialized).
    #[serde(skip_serializing)]
    pub volume_24h_qty: u64,
    /// Newest resting limit order timestamp (internal `newly_listed` sort key).
    #[serde(skip_serializing)]
    pub newly_listed_at_ms: i64,
}

/// Per-request saved screen match summary (counts only or counts plus SKUs).
#[derive(Debug, Clone, Serialize)]
pub struct ScreenerScreenResult {
    /// Saved screen id supplied by the client.
    pub id: String,
    /// Total matching SKUs for this screen.
    pub total: usize,
    /// Matching SKUs in canonical `top_volume` order when requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skus: Option<Vec<String>>,
    /// True when `skus` was truncated by the per-request SKU budget.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skus_truncated: bool,
}

/// Response for `GET /api/screener`.
#[derive(Debug, Clone, Serialize)]
pub struct ScreenerResponse {
    /// Requested page of matching compact rows.
    pub items: Vec<ScreenerRow>,
    /// Total matching SKUs after conditions and search before pagination.
    pub total: usize,
    /// 1-based page number.
    pub page: usize,
    /// Page size.
    pub per_page: usize,
    /// Total pages.
    pub total_pages: usize,
    /// Number of catalog SKUs available to the Screener.
    pub market_count: usize,
    /// Number of analyst consensus rows available to the Screener.
    pub consensus_count: usize,
    /// Saved screen match summaries in request order.
    pub screens: Vec<ScreenerScreenResult>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
