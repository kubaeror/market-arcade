//! Serializable market views returned by engine queries and commands.

use serde::{Deserialize, Serialize};

use crate::error::EngineErrorInfo;
use crate::market::Order;
use crate::market::state::{
    IcebergStatus, LadderDistribution, OrderKind, OrderSide, OrderStatus, TriggerReference,
};

/// Public order view (no internal escrow maps exposed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderView {
    /// Order id.
    pub id: String,
    /// Owner profile/actor id.
    pub owner_id: String,
    /// SKU id.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Buy or sell.
    pub side: OrderSide,
    /// Stored kind (`limit` or `market`).
    pub kind: OrderKind,
    /// Limit price in cents (`null` for market tickets).
    pub price_cents: Option<i64>,
    /// Original quantity.
    pub qty: u64,
    /// Filled quantity.
    pub filled_qty: u64,
    /// Remaining open quantity (0 for terminal orders).
    pub remaining_qty: u64,
    /// Lifecycle status.
    pub status: OrderStatus,
    /// Creation world timestamp.
    pub created_at_ms: i64,
    /// Last update world timestamp.
    pub updated_at_ms: i64,
    /// Parent ladder id.
    pub ladder_id: Option<String>,
    /// Parent iceberg id.
    pub iceberg_id: Option<String>,
    /// Remaining escrowed cash in cents.
    pub escrow_cash_cents: i64,
    /// Remaining escrowed units.
    pub escrow_units: u64,
    /// Gross filled notional in cents.
    pub filled_notional_cents: i64,
    /// Average fill price in cents.
    pub average_fill_price_cents: Option<i64>,
    /// Broad owner category (`profile`, `bot`, `market_maker`, `venue`, …).
    #[serde(default)]
    pub owner_kind: String,
    /// Whether the order belongs to the backed Market Maker venue.
    #[serde(default)]
    pub is_market_maker: bool,
    /// Stop/trailing trigger price in cents (T38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_price_cents: Option<i64>,
    /// Trigger observation source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_reference: Option<TriggerReference>,
    /// Trailing distance in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_offset_bps: Option<u32>,
    /// Trailing observed extreme in cents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_extreme_cents: Option<i64>,
    /// Whether a stop/trailing trigger has fired.
    #[serde(default)]
    pub triggered: bool,
    /// Activated child order id after a stop trigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activated_order_id: Option<String>,
    /// Signed pegged offset from reference in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg_offset_bps: Option<i64>,
    /// Pending latency activation tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_until_tick: Option<u64>,
}

/// Broad owner category classification used by order read models.
#[must_use]
pub fn owner_kind_for(owner_id: &str) -> &'static str {
    if owner_id == crate::market::MARKET_MAKER_ACTOR_ID {
        "market_maker"
    } else if owner_id.starts_with("p_") {
        "profile"
    } else if owner_id.starts_with("bot_") {
        "bot"
    } else if owner_id.starts_with("contact_") {
        "contact"
    } else if owner_id.starts_with("quiet_") {
        "quiet"
    } else if owner_id.starts_with("vault_") {
        "venue"
    } else {
        "actor"
    }
}

impl From<&Order> for OrderView {
    fn from(order: &Order) -> Self {
        Self {
            id: order.id.clone(),
            owner_id: order.owner_id.clone(),
            sku: order.sku.clone(),
            display_name: None,
            side: order.side,
            kind: order.kind,
            price_cents: order.price_cents,
            qty: order.qty,
            filled_qty: order.filled_qty,
            remaining_qty: order.remaining_qty,
            status: order.status,
            created_at_ms: order.created_at_ms,
            updated_at_ms: order.updated_at_ms,
            ladder_id: order.ladder_id.clone(),
            iceberg_id: order.iceberg_id.clone(),
            escrow_cash_cents: order.escrow.cash_cents,
            escrow_units: order.escrow_units(),
            filled_notional_cents: order.filled_notional_cents,
            average_fill_price_cents: order.average_fill_price_cents(),
            owner_kind: owner_kind_for(&order.owner_id).to_string(),
            is_market_maker: order.owner_id == crate::market::MARKET_MAKER_ACTOR_ID,
            trigger_price_cents: None,
            trigger_reference: None,
            trail_offset_bps: None,
            trail_extreme_cents: None,
            triggered: false,
            activated_order_id: None,
            peg_offset_bps: None,
            pending_until_tick: None,
        }
    }
}

/// Public view of an iceberg group (owner-facing; public book shows tips only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcebergView {
    /// Iceberg id.
    pub id: String,
    /// Owner profile/actor id.
    pub owner_id: String,
    /// SKU id.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Buy or sell.
    pub side: OrderSide,
    /// Limit price in cents.
    pub price_cents: i64,
    /// Visible tip quantity.
    pub tip_qty: u64,
    /// Original total quantity.
    pub total_qty: u64,
    /// Filled quantity across all children.
    pub filled_qty: u64,
    /// Hidden unrevealed quantity still escrowed.
    pub hidden_qty: u64,
    /// Current visible child order id.
    pub current_order_id: Option<String>,
    /// Group status.
    pub status: IcebergStatus,
    /// Creation world timestamp.
    pub created_at_ms: i64,
    /// Cancellation timestamp.
    pub cancelled_at_ms: Option<i64>,
}

/// One trade print generated by a public fill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeView {
    /// Global Tape entry id.
    pub tape_id: u64,
    /// Internal trade id.
    pub trade_id: u64,
    /// Game-time timestamp.
    pub world_time_ms: i64,
    /// SKU id.
    pub sku: String,
    /// Units traded.
    pub qty: u64,
    /// Unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Seller fee in cents.
    pub fee_cents: i64,
    /// Buyer profile/actor id.
    pub buyer_id: String,
    /// Resolved public buyer display label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_label: Option<String>,
    /// Seller profile/actor id.
    pub seller_id: String,
    /// Resolved public seller display label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seller_label: Option<String>,
    /// Aggressor side.
    pub side: OrderSide,
    /// Taker order id.
    pub order_id: Option<String>,
    /// Maker order id.
    pub maker_order_id: Option<String>,
    /// Big-print flag.
    pub big_print: bool,
    /// Purchase lock expiry applied to buyer items.
    pub unlock_at_ms: i64,
    /// Buyer fee charged on this fill in cents (T38 profile; 0 legacy).
    #[serde(default)]
    pub buyer_fee_cents: i64,
    /// Seller fee charged on this fill in cents.
    #[serde(default)]
    pub seller_fee_cents: i64,
    /// Maker rebate paid from collected fees in cents (T38 profile).
    #[serde(default)]
    pub maker_rebate_cents: i64,
}

/// Result of placing an order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceOrderOutcome {
    /// Created/resting or terminal order view.
    pub order: OrderView,
    /// Iceberg group view when the order kind is iceberg.
    #[serde(default)]
    pub iceberg: Option<IcebergView>,
    /// Public fills generated by this command.
    pub trades: Vec<TradeView>,
}

/// Result of cancelling an order (or iceberg child order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelOrderOutcome {
    /// Cancelled order view.
    pub order: OrderView,
    /// Whether anything was open before cancellation.
    pub cancelled: bool,
    /// Cash released from escrow in cents.
    pub released_cents: i64,
    /// Items released from escrow in units.
    pub released_units: u64,
    /// Cancelled iceberg group view when applicable.
    #[serde(default)]
    pub iceberg: Option<IcebergView>,
}

/// Previewed fill level for an order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderPreviewLevel {
    /// 1-based fill walk level index.
    #[serde(default)]
    pub level: u8,
    /// Execution price in cents.
    pub price_cents: i64,
    /// Units expected at this price.
    pub qty: u64,
    /// Cumulative units filled down to this level.
    #[serde(default)]
    pub cumulative_qty: u64,
    /// Gross value in cents.
    pub gross_cents: i64,
    /// Public owner labels matched at this level.
    #[serde(default)]
    pub owner_labels: Vec<String>,
    /// Concrete derived quote ids matched at this level.
    #[serde(default)]
    pub quote_ids: Vec<String>,
    /// Source tags matched at this level (`liquidity_desk` / `order_book`).
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Full preview of a limit/market/iceberg order against the current book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderPreview {
    /// `limit`, `market` or `iceberg`.
    pub kind: String,
    /// Buy or sell.
    pub side: OrderSide,
    /// SKU id.
    pub sku: String,
    /// Requested quantity.
    pub qty: u64,
    /// Limit price in cents when applicable.
    pub price_cents: Option<i64>,
    /// Visible tip quantity for iceberg orders.
    pub tip_qty: Option<u64>,
    /// Suggested IOC confirm price (max for buy, min for sell).
    pub confirm_price_cents: Option<i64>,
    /// Best opposite resting price before walking.
    pub best_price_cents: Option<i64>,
    /// Average immediate fill price.
    pub average_fill_price_cents: Option<i64>,
    /// Worst immediate fill price.
    pub worst_fill_price_cents: Option<i64>,
    /// Slippage versus best opposite price in bps.
    pub slippage_bps: i64,
    /// Immediate fill quantity.
    pub immediate_fill_qty: u64,
    /// Immediate fill gross value in cents.
    pub immediate_gross_cents: i64,
    /// Seller fee on immediate fills in cents (0 for buys).
    pub fee_cents: i64,
    /// Net immediate proceeds for sells (`gross - fee`), 0 for buys.
    pub net_proceeds_cents: i64,
    /// Quantity that will rest after immediate fills.
    pub resting_qty: u64,
    /// Notional of the resting remainder at the limit price.
    pub resting_notional_cents: i64,
    /// Estimated total gross value (immediate gross + resting notional).
    pub estimated_gross_cents: i64,
    /// Cash required to confirm (immediate fills + resting buy escrow).
    pub escrow_required_cents: i64,
    /// Items required to confirm (sell quantity).
    pub escrow_required_units: u64,
    /// Effective purchase lock for bought items in milliseconds.
    pub lock_ms: i64,
    /// Unlock timestamp for immediate buyer fills.
    pub unlock_at_ms: Option<i64>,
    /// Available cash for the acting owner in cents.
    pub available_cash_cents: i64,
    /// Aggregated immediate fill levels.
    pub levels: Vec<OrderPreviewLevel>,
    /// Whether at least one crossed resting order was skipped for self-match.
    pub self_match_skipped: bool,
    /// Weighted average immediate fill price (same value as
    /// `average_fill_price_cents`, explicit T36 name).
    #[serde(default)]
    pub weighted_average_price_cents: Option<i64>,
    /// Whether an IOC market order filled only part of the requested quantity.
    #[serde(default)]
    pub partial_fill: bool,
    /// Quantity left unfilled after immediate matching.
    #[serde(default)]
    pub unfilled_qty: u64,
    /// Selected derived quote id echoed from the request, when supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_quote_id: Option<String>,
    /// Liquidity book generation used for the preview.
    #[serde(default)]
    pub quote_generation: u64,
    /// Executable book source tag (`liquidity_desk` / `order_book`).
    #[serde(default)]
    pub book_source: String,
    /// Stop/trailing trigger price echoed from the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_price_cents: Option<i64>,
    /// Trigger observation source echoed from the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_reference: Option<TriggerReference>,
    /// Trailing distance in bps echoed from the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_offset_bps: Option<u32>,
    /// Signed pegged offset in bps echoed from the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg_offset_bps: Option<i64>,
    /// Derived pegged price in cents at preview time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pegged_price_cents: Option<i64>,
    /// Deterministic submission latency in ticks for this order.
    #[serde(default)]
    pub latency_ticks: u32,
    /// Max queue TTL in ticks.
    #[serde(default)]
    pub queue_ttl_ticks: u32,
    /// Buyer fee charged on immediate fills (T38 profile; 0 legacy).
    #[serde(default)]
    pub buyer_fee_cents: i64,
    /// Taker fee rate in bps active for preview.
    #[serde(default)]
    pub taker_fee_bps: u64,
    /// Maker fee rate in bps active for preview.
    #[serde(default)]
    pub maker_fee_bps: u64,
    /// Maker rebate rate in bps active for preview.
    #[serde(default)]
    pub maker_rebate_bps: u64,
    /// Active trade-hold profile id (`game_30m` or `realism_7d`).
    #[serde(default)]
    pub trade_hold_profile: String,
    /// Active trade-hold duration in game milliseconds.
    #[serde(default)]
    pub trade_hold_ms: i64,
}

/// Ladder child order view with progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderChildView {
    /// Child order id.
    pub order_id: String,
    /// Step limit price in cents.
    pub price_cents: i64,
    /// Step quantity.
    pub qty: u64,
    /// Filled quantity.
    pub filled_qty: u64,
    /// Remaining quantity.
    pub remaining_qty: u64,
    /// Child status.
    pub status: OrderStatus,
}

/// Ladder group view with progress and children.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderView {
    /// Ladder id.
    pub id: String,
    /// Owner profile/actor id.
    pub owner_id: String,
    /// SKU id.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Buy or sell.
    pub side: OrderSide,
    /// Total quantity.
    pub total_qty: u64,
    /// Start limit price in cents.
    pub start_price_cents: i64,
    /// End limit price in cents.
    pub end_price_cents: i64,
    /// Number of steps.
    pub steps: u8,
    /// Quantity distribution mode.
    pub distribution: LadderDistribution,
    /// Created timestamp.
    pub created_at_ms: i64,
    /// Cancellation flag.
    pub cancelled: bool,
    /// Cancellation timestamp.
    pub cancelled_at_ms: Option<i64>,
    /// Derived group status: `open`, `partial`, `filled`, `cancelled`.
    pub status: String,
    /// Total filled quantity.
    pub filled_qty: u64,
    /// Remaining escrowed cash across open children.
    pub remaining_escrow_cents: i64,
    /// Remaining escrowed units across open children.
    pub remaining_escrow_units: u64,
    /// Child order progress views.
    pub children: Vec<LadderChildView>,
}

/// Preview row for one ladder step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderStepPreview {
    /// Step index (0-based).
    pub index: usize,
    /// Limit price in cents.
    pub price_cents: i64,
    /// Quantity at this step.
    pub qty: u64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Immediate fill quantity expected at this step.
    pub immediate_fill_qty: u64,
    /// Immediate fees for sells.
    pub fee_cents: i64,
    /// Cash escrow required for this child step.
    pub escrow_required_cents: i64,
}

/// Preview of a ladder (aggregate of child previews).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderPreview {
    /// Buy or sell.
    pub side: OrderSide,
    /// SKU id.
    pub sku: String,
    /// Total quantity.
    pub total_qty: u64,
    /// Number of steps.
    pub steps: u8,
    /// Distribution mode.
    pub distribution: LadderDistribution,
    /// Per-step previews in order.
    pub children: Vec<LadderStepPreview>,
    /// Sum of child gross notionals.
    pub total_gross_cents: i64,
    /// Sum of immediate seller fees (0 for buys).
    pub total_fee_cents: i64,
    /// Sum of cash required across children.
    pub total_escrow_required_cents: i64,
    /// Items required across children.
    pub total_escrow_required_units: u64,
}

/// Result of creating a ladder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceLadderOutcome {
    /// Created ladder view.
    pub ladder: LadderView,
    /// Child order views in step order.
    pub orders: Vec<OrderView>,
    /// All public fills generated by immediate crossing children.
    pub trades: Vec<TradeView>,
}

/// Result of cancelling a ladder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelLadderOutcome {
    /// Cancelled ladder view.
    pub ladder: LadderView,
    /// Number of open child orders cancelled.
    pub cancelled_orders: u64,
    /// Cash released in cents.
    pub released_cents: i64,
    /// Items released in units.
    pub released_units: u64,
}

/// Preview details for a basket leg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketLegPreview {
    /// Leg index (0-based).
    pub index: usize,
    /// Leg kind.
    pub kind: String,
    /// Optional target SKU.
    pub sku: Option<String>,
    /// Whether the leg is valid/executable.
    pub ok: bool,
    /// True when the leg would be skipped because an earlier leg failed with
    /// `stop_on_failure` enabled.
    #[serde(default)]
    pub skipped: bool,
    /// Error details when `ok` is false.
    pub error: Option<EngineErrorInfo>,
    /// Single-order preview when applicable.
    pub order_preview: Option<OrderPreview>,
    /// Ladder preview when applicable.
    pub ladder_preview: Option<LadderPreview>,
    /// Cancellation target description for cancel legs.
    pub cancel_target: Option<String>,
}

/// Preview of a whole basket (sequential simulation on a clone).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketPreview {
    /// Stop-on-failure flag from the request.
    pub stop_on_failure: bool,
    /// Per-leg previews in controller order.
    pub legs: Vec<BasketLegPreview>,
    /// Aggregate estimated buy cash required.
    pub total_estimated_cost_cents: i64,
    /// Aggregate estimated sell net proceeds.
    pub total_estimated_proceeds_cents: i64,
    /// Aggregate estimated seller fees.
    pub total_fees_cents: i64,
    /// Number of legs that would fail.
    pub failure_count: usize,
    /// Whether every leg is valid.
    pub all_ok: bool,
}

/// Result of executing one basket leg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketLegResult {
    /// Leg index (0-based).
    pub index: usize,
    /// Leg kind.
    pub kind: String,
    /// Optional target SKU.
    pub sku: Option<String>,
    /// `executed`, `failed` or `skipped`.
    pub status: String,
    /// Error details when `failed`.
    pub error: Option<EngineErrorInfo>,
    /// Created/affected order view.
    pub order: Option<OrderView>,
    /// Created/affected ladder view.
    pub ladder: Option<LadderView>,
    /// Cancelled iceberg group view.
    pub iceberg: Option<IcebergView>,
    /// Cancellation release details (`released_cents`, `released_units`).
    pub released_cents: i64,
    /// Units released by a cancel leg.
    pub released_units: u64,
    /// Public fills generated by this leg.
    pub trades: Vec<TradeView>,
}

/// Result of executing a basket sequentially.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketExecuteResult {
    /// Stop-on-failure flag used.
    pub stop_on_failure: bool,
    /// Per-leg results in controller order.
    pub legs: Vec<BasketLegResult>,
    /// Number of executed legs.
    pub executed: usize,
    /// Number of failed legs.
    pub failed: usize,
    /// Number of skipped legs (only with `stop_on_failure`).
    pub skipped: usize,
}
