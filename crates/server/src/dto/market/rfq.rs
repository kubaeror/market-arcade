//! Market RFQ and SOR DTOs.

use engine::market::views::TradeView;
use serde::Serialize;

/// Public RFQ capability/cap summary.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqConfigView {
    /// Maximum open requests per account.
    pub max_open_requests_per_agent: u8,
    /// Request TTL in ticks.
    pub request_ttl_ticks: u32,
    /// Minimum quote size units.
    pub min_quote_size_units: u64,
    /// Maximum quote size units.
    pub max_quote_size_units: u64,
    /// Maximum quotes per request.
    pub max_quotes_per_request: u8,
    /// Price improvement cap in bps.
    pub price_improvement_cap_bps: u64,
    /// Maximum exposure in cents.
    pub exposure_cap_cents: i64,
}

/// Response for `GET /api/market/rfq`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqViewResponse {
    /// Viewer-scoped RFQ view fields.
    #[serde(flatten)]
    pub view: engine::market::rfq::RfqView,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `POST /api/market/rfq/requests`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqRequestResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Created/replayed request view.
    pub request: engine::market::rfq::RfqRequestView,
}

/// Response for RFQ quote create/cancel.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqQuoteResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Quote view.
    pub quote: engine::market::rfq::RfqQuoteView,
}

/// Response for RFQ quote acceptance.
#[derive(Debug, Clone, Serialize)]
pub struct MarketRfqAcceptResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Executed RFQ trade receipt.
    pub trade: engine::market::rfq::RfqTradeView,
    /// Public fill attribution view (also printed to the Global Tape).
    pub fill: TradeView,
}

/// Response for deterministic SOR preview.
#[derive(Debug, Clone, Serialize)]
pub struct MarketSorPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Deterministic fee-net route preview.
    pub preview: engine::market::sor::SorPreview,
}
