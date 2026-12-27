//! Order-book, quote and candle query views.

use serde::{Deserialize, Serialize};

use crate::market::views::OrderView;

/// Maximum executable depth levels returned per side (payload cap).
pub const MARKET_DEPTH_MAX_LEVELS: usize = 20;
/// Maximum offers included per executable price level (payload cap).
pub const MARKET_DEPTH_MAX_OFFERS_PER_LEVEL: usize = 8;
/// Maximum total executable offers included in one book payload cap.
pub const MARKET_DEPTH_MAX_OFFERS: usize = 64;
/// Source tag for executable derived account-backed desk quotes.
pub const MARKET_DEPTH_SOURCE_PREFIX: &str = "liquidity_desk";

/// One executable account-owned offer inside a Market depth price level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketDepthOffer {
    /// Deterministic quote id for derived desk liquidity (`None` for resting orders).
    #[serde(default)]
    pub quote_id: Option<String>,
    /// Resting order id for real book liquidity (`None` for derived quotes).
    #[serde(default)]
    pub order_id: Option<String>,
    /// Owning account actor id (raw internal/DTO id).
    pub owner_actor_id: String,
    /// Public owner display label (never a raw internal id).
    pub owner_label: String,
    /// Stable source tag (`liquidity_desk`, `order_book`, …).
    pub source: String,
    /// Execution price in cents.
    pub price_cents: i64,
    /// Executable quantity at this offer.
    pub qty: u64,
    /// Whether the offer is executable.
    pub executable: bool,
    /// Quote mandate generation (0 for real orders).
    pub generation: u64,
    /// Quote mandate revision (0 for real orders).
    pub revision: u64,
    /// Tick the quote generation was issued (0 for real orders).
    pub issued_tick: u64,
    /// Tick the quote expires (0 for real orders).
    pub expires_tick: u64,
    /// Quote TTL in ticks (0 for real orders).
    pub ttl_ticks: u64,
    /// Quote expiry game timestamp in ms (0 for real orders).
    pub expires_at_ms: i64,
    /// 1-based price level index best-first.
    pub level: u8,
}

/// One executable Market depth price level with bounded concrete offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketDepthLevel {
    /// 1-based level index best-first.
    pub level: u8,
    /// Price in cents.
    pub price_cents: i64,
    /// Aggregate executable quantity at this price.
    pub qty: u64,
    /// Cumulative quantity from best level down to this level.
    pub cumulative_qty: u64,
    /// Number of open offers/orders aggregated at this level.
    pub order_count: usize,
    /// Concrete offers (capped by payload limits).
    pub offers: Vec<MarketDepthOffer>,
}

/// Bounded executable Market depth book with account-owned offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketDepthBook {
    /// SKU id.
    pub sku: String,
    /// Whether executable offers exist on either side.
    pub executable: bool,
    /// Primary source tag (`liquidity_desk`, `order_book` or `none`).
    pub source: String,
    /// Quote generation.
    pub generation: u64,
    /// World revision when read.
    pub revision: u64,
    /// Mid price in cents.
    pub mid_cents: Option<i64>,
    /// Spread in bps of mid.
    pub spread_bps: Option<i64>,
    /// Bid levels best-first.
    pub bids: Vec<MarketDepthLevel>,
    /// Ask levels best-first.
    pub asks: Vec<MarketDepthLevel>,
}

/// Compact executable depth summary used by Market card/list summaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketDepthSummary {
    /// Best bid price in cents.
    pub best_bid_cents: Option<i64>,
    /// Aggregate executable quantity at best bid.
    pub best_bid_qty: Option<u64>,
    /// Best bid source tag.
    pub best_bid_source: Option<String>,
    /// Best ask price in cents.
    pub best_ask_cents: Option<i64>,
    /// Aggregate executable quantity at best ask.
    pub best_ask_qty: Option<u64>,
    /// Best ask source tag.
    pub best_ask_source: Option<String>,
    /// Total executable bid depth units across capped levels.
    pub bid_depth_units: u64,
    /// Total executable ask depth units across capped levels.
    pub ask_depth_units: u64,
    /// Number of executable bid levels returned.
    pub bid_level_count: u64,
    /// Number of executable ask levels returned.
    pub ask_level_count: u64,
    /// Number of executable offers returned across both sides.
    pub offer_count: u64,
    /// Mid price in cents.
    pub mid_cents: Option<i64>,
    /// Spread in bps of mid.
    pub spread_bps: Option<i64>,
    /// Whether executable depth exists.
    pub executable: bool,
    /// Primary source tag.
    pub source: String,
    /// Quote generation.
    pub generation: u64,
    /// World revision.
    pub revision: u64,
}

/// Aggregated order-book price level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderBookLevel {
    /// Price in cents.
    pub price_cents: i64,
    /// Aggregate open quantity (iceberg tips only).
    pub qty: u64,
    /// Number of open orders at this price.
    pub order_count: usize,
    /// Cumulative quantity from the top of book down to this level.
    pub cumulative_qty: u64,
    /// Quantity belonging to the viewer profile (0 when anonymous).
    pub own_qty: u64,
    /// Quantity belonging to the backed Market Maker venue on this level.
    #[serde(default)]
    pub market_maker_qty: u64,
    /// Number of backed Market Maker orders on this level.
    #[serde(default)]
    pub market_maker_order_count: usize,
}

/// Public order book view (top levels, tips only, optional own marker).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderBookView {
    /// SKU id.
    pub sku: String,
    /// Bid levels best-first (up to requested depth).
    pub bids: Vec<OrderBookLevel>,
    /// Ask levels best-first (up to requested depth).
    pub asks: Vec<OrderBookLevel>,
    /// Best bid price.
    pub best_bid_cents: Option<i64>,
    /// Best ask price.
    pub best_ask_cents: Option<i64>,
    /// Mid price when both sides exist.
    pub mid_cents: Option<i64>,
    /// Spread in bps of mid.
    pub spread_bps: Option<i64>,
    /// Last trade price.
    pub last_price_cents: Option<i64>,
    /// Simulated Steam reference price.
    pub reference_price_cents: i64,
    /// Canonical Fair Value Mark.
    pub fvm_cents: i64,
    /// Viewer's open orders on this SKU (empty when anonymous).
    #[serde(default)]
    pub own_orders: Vec<OrderView>,
}

/// Market quote and stats summary queried by server/frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketQuote {
    /// SKU id.
    pub sku: String,
    /// Catalog heuristic seed price in cents.
    pub seed_price_cents: i64,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents (viewer-excluded when a viewer is supplied).
    pub fvm_cents: i64,
    /// FVM confidence in bps.
    pub confidence_bps: i64,
    /// Best bid price in cents.
    pub best_bid_cents: Option<i64>,
    /// Best ask price in cents.
    pub best_ask_cents: Option<i64>,
    /// Mid price in cents.
    pub mid_cents: Option<i64>,
    /// Spread in bps of mid.
    pub spread_bps: Option<i64>,
    /// Last trade price in cents.
    pub last_price_cents: Option<i64>,
    /// 24h change in bps.
    pub change_24h_bps: Option<i64>,
    /// 7d change in bps.
    pub change_7d_bps: Option<i64>,
    /// 24h volume in units.
    pub volume_24h_qty: u64,
    /// 24h gross volume in cents.
    pub volume_24h_gross_cents: i64,
    /// Recent candle close sparkline (oldest to newest).
    pub sparkline: Vec<i64>,
    /// 24h high in cents.
    pub high_24h_cents: Option<i64>,
    /// 24h low in cents.
    pub low_24h_cents: Option<i64>,
    /// Liquidity tier (`high`, `medium`, `low`).
    pub liquidity_tier: String,
    /// Derived volatility estimate in bps (speed/clustering aware).
    #[serde(default)]
    pub volatility_bps: i64,
    /// Advisory derived spread hint in bps.
    #[serde(default)]
    pub spread_hint_bps: i64,
    /// Derived reference offset from the catalog anchor in bps.
    #[serde(default)]
    pub mid_offset_bps: i64,
}

/// Compact quote view without the recent-close sparkline. Used by list/mover
/// read paths that only need sorting/filtering keys or select a few rows
/// before building full summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarketQuoteLite {
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents (viewer-excluded when a viewer is supplied).
    pub fvm_cents: i64,
    /// FVM confidence in bps.
    pub confidence_bps: i64,
    /// Best bid price in cents.
    pub best_bid_cents: Option<i64>,
    /// Best ask price in cents.
    pub best_ask_cents: Option<i64>,
    /// Mid price in cents.
    pub mid_cents: Option<i64>,
    /// Spread in bps of mid.
    pub spread_bps: Option<i64>,
    /// Last trade price in cents.
    pub last_price_cents: Option<i64>,
    /// 24h change in bps.
    pub change_24h_bps: Option<i64>,
    /// 7d change in bps.
    pub change_7d_bps: Option<i64>,
    /// 24h volume in units.
    pub volume_24h_qty: u64,
    /// 24h gross volume in cents.
    pub volume_24h_gross_cents: i64,
    /// 24h high in cents.
    pub high_24h_cents: Option<i64>,
    /// 24h low in cents.
    pub low_24h_cents: Option<i64>,
    /// Derived volatility estimate in bps (speed/clustering aware).
    pub volatility_bps: i64,
    /// Advisory derived spread hint in bps.
    pub spread_hint_bps: i64,
    /// Derived reference offset from the catalog anchor in bps.
    pub mid_offset_bps: i64,
}

/// Candle aggregation interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandleInterval {
    /// 5-minute tick candles.
    #[serde(rename = "5m")]
    FiveMinutes,
    /// Hourly aggregated candles.
    #[serde(rename = "1h")]
    OneHour,
    /// Daily aggregated candles.
    #[serde(rename = "1d")]
    OneDay,
}

impl CandleInterval {
    /// Parses `5m`, `1h` or `1d`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::WorldError::Domain`] validation error for unknown values.
    pub fn parse(value: &str) -> Result<Self, crate::WorldError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "5m" | "5min" => Ok(Self::FiveMinutes),
            "1h" | "60m" => Ok(Self::OneHour),
            "1d" | "day" => Ok(Self::OneDay),
            other => Err(crate::WorldError::Domain(domain::DomainError::Validation(
                format!("invalid candle interval `{other}`"),
            ))),
        }
    }

    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FiveMinutes => "5m",
            Self::OneHour => "1h",
            Self::OneDay => "1d",
        }
    }
}

/// Filter for `GET /api/market/orders`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatusFilter {
    /// Open orders only (`open`, `partially_filled`).
    Open,
    /// Terminal order history (`filled`, `cancelled`).
    History,
    /// All orders.
    All,
}
