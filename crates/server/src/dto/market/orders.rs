//! Market order placement, preview, cancellation, ladder and basket DTOs.

use engine::market::requests::OrderRequest;
use engine::market::{
    BasketExecuteResult, BasketPreview, CancelLadderOutcome, CancelOrderOutcome, IcebergView,
    LadderPreview, LadderView, MarketOrderSelection, OrderPreview, OrderView, PlaceLadderOutcome,
    PlaceOrderOutcome,
};
use serde::{Deserialize, Serialize};

/// Additive T36 Market order request body: legacy [`OrderRequest`] fields
/// plus optional selection/generation/slippage/price-cap guards.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketOrderRequestDto {
    /// Legacy order request fields flattened at the JSON top level.
    #[serde(flatten)]
    pub order: OrderRequest,
    /// Optional expected liquidity book/quote generation guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<u64>,
    /// Optional maximum slippage versus best opposite price in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_slippage_bps: Option<i64>,
    /// Optional maximum fill price cap in cents (buy orders).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_price_cents: Option<i64>,
    /// Optional minimum fill price floor in cents (sell orders).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_price_cents: Option<i64>,
}

impl MarketOrderRequestDto {
    /// Builds the additive engine selection guard struct.
    #[must_use]
    pub fn selection(&self) -> MarketOrderSelection {
        MarketOrderSelection {
            expected_generation: self.expected_generation,
            max_slippage_bps: self.max_slippage_bps,
            max_price_cents: self.max_price_cents,
            min_price_cents: self.min_price_cents,
        }
    }
}

/// Flattened preview response envelope.
#[derive(Debug, Clone, Serialize)]
pub struct OrderPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Preview fields flattened at top level.
    #[serde(flatten)]
    pub preview: OrderPreview,
}

/// Flattened order placement response envelope.
#[derive(Debug, Clone, Serialize)]
pub struct PlaceOrderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Order, iceberg and trades flattened at top level.
    #[serde(flatten)]
    pub outcome: PlaceOrderOutcome,
}

/// Flattened order cancellation response.
#[derive(Debug, Clone, Serialize)]
pub struct CancelOrderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Cancellation fields flattened.
    #[serde(flatten)]
    pub outcome: CancelOrderOutcome,
}

/// Flattened ladder preview response.
#[derive(Debug, Clone, Serialize)]
pub struct LadderPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Ladder preview fields flattened.
    #[serde(flatten)]
    pub preview: LadderPreview,
}

/// Flattened ladder creation response.
#[derive(Debug, Clone, Serialize)]
pub struct PlaceLadderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Ladder outcome fields flattened.
    #[serde(flatten)]
    pub outcome: PlaceLadderOutcome,
}

/// Flattened ladder cancellation response.
#[derive(Debug, Clone, Serialize)]
pub struct CancelLadderResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Ladder cancellation fields flattened.
    #[serde(flatten)]
    pub outcome: CancelLadderOutcome,
}

/// Flattened basket preview response.
#[derive(Debug, Clone, Serialize)]
pub struct BasketPreviewResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Basket preview fields flattened.
    #[serde(flatten)]
    pub preview: BasketPreview,
}

/// Flattened basket execution response.
#[derive(Debug, Clone, Serialize)]
pub struct BasketExecuteResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Basket execution fields flattened.
    #[serde(flatten)]
    pub result: BasketExecuteResult,
}

/// Response for `GET /api/market/orders`.
#[derive(Debug, Clone, Serialize)]
pub struct MyOrdersResponse {
    /// Orders matching the status filter (newest first).
    pub items: Vec<OrderView>,
    /// Number of returned orders.
    pub total: usize,
    /// Owner's ladders (newest first).
    pub ladders: Vec<LadderView>,
    /// Owner's iceberg groups (newest first).
    pub icebergs: Vec<IcebergView>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
