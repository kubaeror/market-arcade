//! Serializable market command requests shared by engine and server DTOs.

use serde::{Deserialize, Serialize};

/// Additive Market order selection/guard fields (T36). Kept separate from the
/// legacy [`OrderRequest`] shape so existing clients/struct literals remain
/// source-compatible; the server DTO flattens these onto the JSON request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketOrderSelection {
    /// Optional expected liquidity book/quote generation guard.
    pub expected_generation: Option<u64>,
    /// Optional maximum slippage versus best opposite price in bps.
    pub max_slippage_bps: Option<i64>,
    /// Optional maximum fill price cap in cents (buy orders).
    pub max_price_cents: Option<i64>,
    /// Optional minimum fill price floor in cents (sell orders).
    pub min_price_cents: Option<i64>,
}

/// Request body for order preview / placement.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderRequest {
    /// `limit`, `market` or `iceberg`.
    #[serde(default)]
    pub kind: String,
    /// `buy` or `sell`.
    #[serde(default)]
    pub side: String,
    /// Target SKU id.
    #[serde(default)]
    pub sku: String,
    /// Limit price in cents (required for limit/iceberg).
    #[serde(default)]
    pub price_cents: Option<i64>,
    /// Requested quantity in units (positive).
    #[serde(default)]
    pub qty: i64,
    /// Visible iceberg tip quantity (optional; default from config).
    #[serde(default)]
    pub tip_qty: Option<i64>,
    /// Explicit instance ids for unique sells (optional).
    #[serde(default)]
    pub instance_ids: Option<Vec<String>>,
    /// Confirmed maximum price per unit for market buys (IOC cap).
    #[serde(default)]
    pub max_price_per_unit_cents: Option<i64>,
    /// Confirmed minimum price per unit for market sells (IOC cap).
    #[serde(default)]
    pub min_price_per_unit_cents: Option<i64>,
    /// Optional selected account-backed liquidity quote/level id (T35/T36).
    /// T35 treats this as an optimistic current-quote guard (expired/stale ids
    /// conflict); execution still walks best-price depth. T36 selection binding
    /// can narrow fills to the selected level without changing this contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote_id: Option<String>,
    /// Stop/stop-limit trigger price in cents (T38, config-gated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_price_cents: Option<i64>,
    /// Trigger observation source: `reference` (default), `last` or `trade`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_on: Option<String>,
    /// Trailing-stop distance in bps (T38, config-gated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_offset_bps: Option<i64>,
    /// Signed pegged/relative quote offset from reference in bps (T38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg_offset_bps: Option<i64>,
}

impl OrderRequest {
    /// Builds a request from a basket leg's flattened order fields.
    #[must_use]
    pub fn from_leg(leg: &BasketLegRequest, kind: &str) -> Self {
        Self {
            kind: kind.to_string(),
            side: leg.side.clone(),
            sku: leg.sku.clone(),
            price_cents: leg.price_cents,
            qty: leg.qty,
            tip_qty: leg.tip_qty,
            instance_ids: leg.instance_ids.clone(),
            max_price_per_unit_cents: leg.max_price_per_unit_cents,
            min_price_per_unit_cents: leg.min_price_per_unit_cents,
            quote_id: None,
            trigger_price_cents: leg.trigger_price_cents,
            trigger_on: leg.trigger_on.clone(),
            trail_offset_bps: leg.trail_offset_bps,
            peg_offset_bps: leg.peg_offset_bps,
        }
    }
}

/// Request body for ladder preview / creation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderRequest {
    /// `buy` or `sell`.
    #[serde(default)]
    pub side: String,
    /// Target SKU id.
    #[serde(default)]
    pub sku: String,
    /// Total quantity across all steps.
    #[serde(default)]
    pub total_qty: i64,
    /// First step limit price in cents.
    #[serde(default)]
    pub start_price_cents: Option<i64>,
    /// Last step limit price in cents.
    #[serde(default)]
    pub end_price_cents: Option<i64>,
    /// Number of steps (2–10 from config).
    #[serde(default)]
    pub steps: i64,
    /// `equal`, `linear`, `exponential` or `manual`.
    #[serde(default)]
    pub distribution: String,
    /// Manual per-step quantities (required when `distribution == manual`).
    #[serde(default)]
    pub quantities: Option<Vec<i64>>,
    /// Optional explicit per-step prices (otherwise linearly interpolated).
    #[serde(default)]
    pub prices_cents: Option<Vec<i64>>,
    /// Optional explicit unique instance ids for unique sells.
    #[serde(default)]
    pub instance_ids: Option<Vec<String>>,
}

/// One leg of a basket request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketLegRequest {
    /// `limit`, `market`, `iceberg`, `ladder`, `cancel_order` or `cancel_ladder`.
    #[serde(default)]
    pub kind: String,
    /// `buy` or `sell` for order-like legs.
    #[serde(default)]
    pub side: String,
    /// SKU id for order-like legs.
    #[serde(default)]
    pub sku: String,
    /// Limit price in cents for limit/iceberg legs.
    #[serde(default)]
    pub price_cents: Option<i64>,
    /// Requested quantity for order-like legs.
    #[serde(default)]
    pub qty: i64,
    /// Visible tip quantity for iceberg legs.
    #[serde(default)]
    pub tip_qty: Option<i64>,
    /// Explicit unique instance ids for sell legs.
    #[serde(default)]
    pub instance_ids: Option<Vec<String>>,
    /// Confirmed maximum unit price for market buys.
    #[serde(default)]
    pub max_price_per_unit_cents: Option<i64>,
    /// Confirmed minimum unit price for market sells.
    #[serde(default)]
    pub min_price_per_unit_cents: Option<i64>,
    /// Nested ladder request for `kind == "ladder"`.
    #[serde(default)]
    pub ladder: Option<LadderRequest>,
    /// Order id for `kind == "cancel_order"`.
    #[serde(default)]
    pub order_id: Option<String>,
    /// Ladder id for `kind == "cancel_ladder"`.
    #[serde(default)]
    pub ladder_id: Option<String>,
    /// Optional stop trigger price for advanced order legs (T38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_price_cents: Option<i64>,
    /// Optional trigger source (`reference`/`last`/`trade`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_on: Option<String>,
    /// Optional trailing distance bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_offset_bps: Option<i64>,
    /// Optional pegged offset bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg_offset_bps: Option<i64>,
}

/// Ordered basket of legs executed sequentially (not atomic across SKUs).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketRequest {
    /// Whether execution stops at the first failing leg (default `false`).
    #[serde(default)]
    pub stop_on_failure: bool,
    /// Ordered legs.
    #[serde(default)]
    pub legs: Vec<BasketLegRequest>,
}

/// Parsed request kind for a single order command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestOrderKind {
    /// Limit GTC order.
    Limit,
    /// Market IOC order.
    Market,
    /// Iceberg limit order with hidden reserve.
    Iceberg,
    /// Stop-market order (T38, config-gated).
    Stop,
    /// Stop-limit order (T38, config-gated).
    StopLimit,
    /// Trailing stop-market order (T38, config-gated).
    TrailingStop,
    /// Pegged/relative limit quote (T38, config-gated).
    Pegged,
}

impl RequestOrderKind {
    /// Parses `limit`, `market`, `iceberg`, `stop`, `stop_limit`,
    /// `trailing_stop` or `pegged`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::WorldError::InvalidOrderKind`] for unknown values.
    pub fn parse(value: &str) -> Result<Self, crate::WorldError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "limit" => Ok(Self::Limit),
            "market" => Ok(Self::Market),
            "iceberg" => Ok(Self::Iceberg),
            "stop" => Ok(Self::Stop),
            "stop_limit" | "stop-limit" => Ok(Self::StopLimit),
            "trailing_stop" | "trailing-stop" => Ok(Self::TrailingStop),
            "pegged" => Ok(Self::Pegged),
            other => Err(crate::WorldError::InvalidOrderKind(other.to_string())),
        }
    }

    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Limit => "limit",
            Self::Market => "market",
            Self::Iceberg => "iceberg",
            Self::Stop => "stop",
            Self::StopLimit => "stop_limit",
            Self::TrailingStop => "trailing_stop",
            Self::Pegged => "pegged",
        }
    }
}
