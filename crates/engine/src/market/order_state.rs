//! Order, escrow, ladder and iceberg state types.

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::inventory::StackLot;

/// Order side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderSide {
    /// Buy order.
    Buy,
    /// Sell order.
    Sell,
}

impl OrderSide {
    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        }
    }

    /// Parses `buy` or `sell`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSide`] for unknown values.
    pub fn parse(value: &str) -> Result<Self, WorldError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "buy" => Ok(Self::Buy),
            "sell" => Ok(Self::Sell),
            other => Err(WorldError::InvalidSide(other.to_string())),
        }
    }

    /// Opposite side.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

/// Stored order kind (`limit` resting/marketable or IOC `market` history).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderKind {
    /// Limit GTC order.
    Limit,
    /// Market IOC order (never rests; kept in history).
    Market,
    /// Stop-market order: waits off-book until its trigger condition fires.
    Stop,
    /// Stop-limit order: waits off-book, then becomes a limit order.
    StopLimit,
    /// Trailing stop-market order whose trigger trails an observed extreme.
    TrailingStop,
    /// Latency-pending limit order queued off-book until its activation tick.
    PendingLimit,
}

impl OrderKind {
    /// Whether the order is a resting book limit order (plain or pegged).
    #[must_use]
    pub const fn is_book_limit(self) -> bool {
        matches!(self, Self::Limit)
    }

    /// Whether the order waits off-book for a trigger/activation tick.
    #[must_use]
    pub const fn is_off_book(self) -> bool {
        matches!(
            self,
            Self::Stop | Self::StopLimit | Self::TrailingStop | Self::PendingLimit
        )
    }
}

/// Order lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    /// Resting with no fills yet.
    Open,
    /// Partially filled and resting.
    PartiallyFilled,
    /// Fully filled.
    Filled,
    /// Cancelled (including IOC remainder cancellations).
    Cancelled,
    /// A stop/trailing order whose trigger condition fired.
    Triggered,
}

impl OrderStatus {
    /// Whether no further fills can happen.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Filled | Self::Cancelled | Self::Triggered)
    }

    /// Whether the order is currently open in the book.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Open | Self::PartiallyFilled)
    }

    /// Canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::PartiallyFilled => "partially_filled",
            Self::Filled => "filled",
            Self::Cancelled => "cancelled",
            Self::Triggered => "triggered",
        }
    }
}

/// Reference price source used to evaluate stop/trailing trigger conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerReference {
    /// Simulated Steam reference price.
    #[default]
    Reference,
    /// Last trade price (falls back to reference when no print exists).
    Last,
    /// Trade print price (same fallback as `last`, explicit trade source).
    Trade,
}

impl TriggerReference {
    /// Parses `reference`, `last` or `trade`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidOrderKind`] naming the unknown trigger
    /// reference.
    pub fn parse(value: &str) -> Result<Self, WorldError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "reference" => Ok(Self::Reference),
            "last" => Ok(Self::Last),
            "trade" => Ok(Self::Trade),
            other => Err(WorldError::InvalidOrderKind(format!(
                "trigger_on `{other}`"
            ))),
        }
    }

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Last => "last",
            Self::Trade => "trade",
        }
    }
}

/// Persisted trigger/trail metadata for stop, stop-limit and trailing orders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopTriggerMeta {
    /// Stop trigger price in cents (`None` for trailing stops).
    #[serde(default)]
    pub trigger_price_cents: Option<i64>,
    /// Observed price source used to evaluate the trigger.
    #[serde(default)]
    pub trigger_reference: TriggerReference,
    /// Trailing distance in bps for trailing stops.
    #[serde(default)]
    pub trailing_offset_bps: Option<u32>,
    /// Best observed extreme price tracked since placement (cents).
    #[serde(default)]
    pub trail_extreme_cents: Option<i64>,
    /// Whether the trigger has fired.
    #[serde(default)]
    pub triggered: bool,
    /// Activated child order id after triggering, when one was created.
    #[serde(default)]
    pub activated_order_id: Option<String>,
}

/// Persisted peg metadata for pegged/relative quote orders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PegMeta {
    /// Signed offset from reference price in bps (positive above reference).
    pub offset_bps: i64,
}

/// Persisted latency queue metadata for pending limit orders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingOrderMeta {
    /// Tick index at which the order enters the book.
    pub activate_tick: u64,
    /// Tick index at which the order was queued (TTL origin).
    pub queued_tick: u64,
}

/// Escrow held by one order or iceberg hidden reserve.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderEscrow {
    /// Remaining locked cash in cents (buy orders / iceberg buy reserves).
    #[serde(default)]
    pub cash_cents: i64,
    /// Escrowed unique instance ids (sell orders).
    #[serde(default)]
    pub instance_ids: Vec<String>,
    /// Escrowed stack lots (sell orders).
    #[serde(default)]
    pub stack_lots: Vec<StackLot>,
}

impl OrderEscrow {
    /// Remaining escrowed units (instances or stack lots).
    #[must_use]
    pub fn units(&self) -> u64 {
        if self.instance_ids.is_empty() {
            self.stack_lots.iter().map(|lot| lot.qty).sum()
        } else {
            u64::try_from(self.instance_ids.len()).unwrap_or(u64::MAX)
        }
    }

    /// Whether no cash or units remain in escrow.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cash_cents == 0 && self.instance_ids.is_empty() && self.stack_lots.is_empty()
    }
}

/// One resting or historical market order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    /// Stable order id (`ord_00000001`).
    pub id: String,
    /// Owner profile id or bot actor id.
    pub owner_id: String,
    /// SKU id.
    pub sku: String,
    /// Buy or sell.
    pub side: OrderSide,
    /// Stored kind.
    pub kind: OrderKind,
    /// Limit price in cents (`None` for market IOC tickets).
    pub price_cents: Option<i64>,
    /// Original quantity of this order/tip.
    pub qty: u64,
    /// Remaining visible quantity (tip remaining for iceberg children).
    pub remaining_qty: u64,
    /// Total filled quantity of this order.
    pub filled_qty: u64,
    /// Gross notional filled by this order in cents.
    #[serde(default)]
    pub filled_notional_cents: i64,
    /// Lifecycle status.
    pub status: OrderStatus,
    /// Creation world timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Last update world timestamp in milliseconds.
    #[serde(default)]
    pub updated_at_ms: i64,
    /// Global priority sequence (price-time priority tiebreak).
    pub seq: u64,
    /// Parent ladder id, if this is a ladder child.
    #[serde(default)]
    pub ladder_id: Option<String>,
    /// Parent iceberg group id, if this is an iceberg tip order.
    #[serde(default)]
    pub iceberg_id: Option<String>,
    /// Remaining escrow reserved for this order.
    #[serde(default)]
    pub escrow: OrderEscrow,
    /// Weekly budget charged when a bot placed this resting buy order.
    #[serde(default)]
    pub budget_charged_cents: i64,
    /// Game week index of `budget_charged_cents`.
    #[serde(default)]
    pub budget_week: u64,
}

impl Order {
    /// Escrow quantity summary.
    #[must_use]
    pub fn escrow_units(&self) -> u64 {
        self.escrow.units()
    }

    /// Average fill price in cents (half-up), if any fill occurred.
    #[must_use]
    pub fn average_fill_price_cents(&self) -> Option<i64> {
        if self.filled_qty == 0 {
            return None;
        }
        domain::money::mul_div_half_up(
            self.filled_notional_cents,
            1,
            i64::try_from(self.filled_qty).unwrap_or(1),
        )
    }
}

/// Ladder quantity distribution mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LadderDistribution {
    /// Equal units per step.
    Equal,
    /// Linearly increasing weights 1..N.
    Linear,
    /// Exponentially increasing weights 2^0..2^(N-1).
    Exponential,
    /// Caller-provided quantities per step.
    Manual,
}

impl LadderDistribution {
    /// Parses the distribution name.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidDistribution`] for unknown values.
    pub fn parse(value: &str) -> Result<Self, WorldError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "equal" => Ok(Self::Equal),
            "linear" => Ok(Self::Linear),
            "exponential" => Ok(Self::Exponential),
            "manual" => Ok(Self::Manual),
            other => Err(WorldError::InvalidDistribution(other.to_string())),
        }
    }

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::Linear => "linear",
            Self::Exponential => "exponential",
            Self::Manual => "manual",
        }
    }
}

/// Ladder group persisted in market state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ladder {
    /// Stable ladder id (`lad_00000001`).
    pub id: String,
    /// Owner profile/actor id.
    pub owner_id: String,
    /// SKU id.
    pub sku: String,
    /// Buy or sell.
    pub side: OrderSide,
    /// Total quantity across child orders.
    pub total_qty: u64,
    /// Start limit price in cents.
    pub start_price_cents: i64,
    /// End limit price in cents.
    pub end_price_cents: i64,
    /// Number of steps.
    pub steps: u8,
    /// Distribution mode.
    pub distribution: LadderDistribution,
    /// Child order ids in step order.
    pub child_order_ids: Vec<String>,
    /// Creation world timestamp.
    pub created_at_ms: i64,
    /// Cancellation marker.
    #[serde(default)]
    pub cancelled: bool,
    /// Cancellation world timestamp.
    #[serde(default)]
    pub cancelled_at_ms: Option<i64>,
}

/// Iceberg group lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IcebergStatus {
    /// Active with hidden or visible remaining quantity.
    Open,
    /// Entire iceberg filled.
    Filled,
    /// Cancelled; remaining escrow returned.
    Cancelled,
}

/// Iceberg group persisted in market state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Iceberg {
    /// Stable iceberg id (`ice_00000001`).
    pub id: String,
    /// Owner profile/actor id.
    pub owner_id: String,
    /// SKU id.
    pub sku: String,
    /// Buy or sell.
    pub side: OrderSide,
    /// Limit price in cents.
    pub price_cents: i64,
    /// Visible tip per child order.
    pub tip_qty: u64,
    /// Original total quantity.
    pub total_qty: u64,
    /// Filled quantity across all children so far.
    #[serde(default)]
    pub filled_qty: u64,
    /// Hidden, unrevealed quantity still escrowed.
    #[serde(default)]
    pub hidden_qty: u64,
    /// Current visible child order id.
    #[serde(default)]
    pub current_order_id: Option<String>,
    /// Group status.
    pub status: IcebergStatus,
    /// Creation world timestamp.
    pub created_at_ms: i64,
    /// Cancellation timestamp.
    #[serde(default)]
    pub cancelled_at_ms: Option<i64>,
    /// Escrow reserved for the hidden reserve.
    #[serde(default)]
    pub hidden_escrow: OrderEscrow,
}
