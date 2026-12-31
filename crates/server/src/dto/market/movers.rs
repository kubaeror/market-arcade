//! Market movers DTOs.

use serde::Serialize;

/// One mover row for the public ticker/movers endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct MarketMover {
    /// SKU id.
    pub sku: String,
    /// Display name.
    pub name: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Image filename.
    pub image: String,
    /// Representative unit price in cents (last trade else FVM).
    pub price_cents: i64,
    /// Last trade price in cents.
    pub last_price_cents: Option<i64>,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// 24h change in bps.
    pub change_24h_bps: Option<i64>,
    /// 7d change in bps.
    pub change_7d_bps: Option<i64>,
    /// 24h volume in units.
    pub volume_24h_qty: u64,
    /// Recent candle close sparkline (oldest to newest).
    pub sparkline: Vec<i64>,
}

/// Response for `GET /api/market/movers`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketMoversResponse {
    /// Requested per-side limit.
    pub limit: usize,
    /// Top gainers by 24h change (descending).
    pub gainers: Vec<MarketMover>,
    /// Top losers by 24h change (most negative first).
    pub losers: Vec<MarketMover>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
