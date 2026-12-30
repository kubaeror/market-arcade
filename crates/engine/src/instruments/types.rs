use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::predictions::OutcomeSide;

/// Hard cap on positions retained per instrument.
pub const MAX_INSTRUMENT_POSITIONS: usize = 128;
/// Hard cap on price-history points per instrument.
pub const MAX_INSTRUMENT_PRICE_HISTORY: usize = 64;
/// Hard cap on bounded instrument event/tape entries.
pub const MAX_INSTRUMENT_EVENTS: usize = 256;
/// Hard cap on stored event-kind bytes.
pub const MAX_INSTRUMENT_EVENT_KIND_LEN: usize = 64;

const fn one() -> u64 {
    1
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_i64(value: &i64) -> bool {
    *value == 0
}

/// Kind of config-gated instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentKind {
    /// Binary contract on a weighted multi-SKU index basket level.
    IndexBasket,
    /// Binary contract linked to an event kind/oracle outcome.
    EventLinked,
}

impl InstrumentKind {
    /// Stable `snake_case` key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IndexBasket => "index_basket",
            Self::EventLinked => "event_linked",
        }
    }
}

/// Lifecycle status of an instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentStatus {
    /// Open for trading until expiry.
    Open,
    /// Settled with a YES/NO outcome.
    Settled,
    /// Voided; cost basis refunded from escrow.
    Void,
}

impl InstrumentStatus {
    /// Stable `snake_case` key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Settled => "settled",
            Self::Void => "void",
        }
    }

    /// Whether the instrument is still tradable/settleable.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Open)
    }
}

/// One weighted leg of an index-basket instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentLeg {
    /// Catalog SKU id.
    pub sku: String,
    /// Weight in bps (legs must sum exactly to 10 000).
    pub weight_bps: i64,
}

/// One actor's binary position in an instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InstrumentPosition {
    /// YES micro-shares held.
    #[serde(default)]
    pub yes_micro: u64,
    /// NO micro-shares held.
    #[serde(default)]
    pub no_micro: u64,
    /// YES cost basis in cents (excluding fees).
    #[serde(default)]
    pub yes_cost_cents: i64,
    /// NO cost basis in cents (excluding fees).
    #[serde(default)]
    pub no_cost_cents: i64,
    /// Realized `PnL` in cents across sells/settlement.
    #[serde(default)]
    pub realized_pnl_cents: i64,
}

impl InstrumentPosition {
    /// Whether no outcome shares remain.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.yes_micro == 0 && self.no_micro == 0
    }

    /// Total remaining cost basis.
    #[must_use]
    pub fn cost_basis_cents(&self) -> i64 {
        self.yes_cost_cents.saturating_add(self.no_cost_cents)
    }
}

/// One bounded instrument price-history point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentPricePoint {
    /// Game timestamp.
    pub at_ms: i64,
    /// YES price in cents.
    pub price_yes_cents: i64,
    /// NO price in cents.
    pub price_no_cents: i64,
    /// YES reserve in micro-shares.
    pub yes_reserve_micro: i64,
    /// NO reserve in micro-shares.
    pub no_reserve_micro: i64,
}

/// One bounded public instrument trade/settlement event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentEvent {
    /// Monotonic event id.
    pub id: u64,
    /// Game timestamp.
    pub at_ms: i64,
    /// Instrument id.
    pub instrument_id: String,
    /// Actor/counterparty (`house` for settlement events).
    pub actor_id: String,
    /// Event kind (`create`, `trade`, `settle`, `void`).
    pub kind: String,
    /// Outcome side for trades.
    #[serde(default)]
    pub side: Option<OutcomeSide>,
    /// Action (`buy`, `sell`, `settle`, `void`).
    pub action: String,
    /// Notional amount in cents.
    #[serde(default)]
    pub amount_cents: i64,
    /// Fee in cents.
    #[serde(default)]
    pub fee_cents: i64,
    /// Price/outcome display value.
    #[serde(default)]
    pub price_cents: i64,
    /// Short note.
    #[serde(default)]
    pub note: String,
}

/// One escrow-backed derivative instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instrument {
    /// Stable id (`inst_000001`).
    pub id: String,
    /// Monotonic serial.
    #[serde(default)]
    pub serial: u64,
    /// Instrument kind.
    pub kind: InstrumentKind,
    /// Issuer/collateral provider actor.
    pub issuer_id: String,
    /// Creation timestamp.
    pub created_at_ms: i64,
    /// Expiry/settlement timestamp.
    pub expiry_ms: i64,
    /// Settlement timestamp when settled/voided.
    #[serde(default)]
    pub settled_at_ms: Option<i64>,
    /// Lifecycle status.
    pub status: InstrumentStatus,
    /// Weighted legs for index baskets (empty for event contracts).
    #[serde(default)]
    pub legs: Vec<InstrumentLeg>,
    /// Strike level in cents for index contracts (reference value if omitted).
    #[serde(default)]
    pub strike_cents: i64,
    /// Reference index value captured at creation.
    #[serde(default)]
    pub reference_index_cents: i64,
    /// Event kind for event-linked contracts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_kind: Option<String>,
    /// Trading fee in bps.
    pub fee_bps: i64,
    /// YES CPMM reserve in micro-shares.
    pub yes_reserve_micro: i64,
    /// NO CPMM reserve in micro-shares.
    pub no_reserve_micro: i64,
    /// Cash escrowed from buys not yet paid out on sells.
    pub pool_cash_cents: i64,
    /// Collateral escrowed from the issuer at creation.
    pub collateral_cents: i64,
    /// Current YES price in cents.
    pub price_yes_cents: i64,
    /// Last price in cents.
    pub last_price_cents: i64,
    /// Cumulative traded gross volume in cents.
    #[serde(default)]
    pub total_volume_cents: i64,
    /// Cumulative fees in cents.
    #[serde(default)]
    pub total_fees_cents: i64,
    /// Cumulative trade count.
    #[serde(default)]
    pub trade_count: u64,
    /// Auto-observed event flag.
    #[serde(default)]
    pub observed_yes: bool,
    /// Explicit deterministic oracle outcome hook for T57.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_outcome: Option<bool>,
    /// Resolved outcome (`Some(true)` YES, `Some(false)` NO).
    #[serde(default)]
    pub resolved_outcome: Option<bool>,
    /// Resolution detail/void reason.
    #[serde(default)]
    pub resolution_detail: String,
    /// Total settlement payouts in cents.
    #[serde(default)]
    pub total_payout_cents: i64,
    /// Bounded price history.
    #[serde(default)]
    pub price_history: Vec<InstrumentPricePoint>,
    /// Actor positions.
    #[serde(default)]
    pub positions: BTreeMap<String, InstrumentPosition>,
}

/// Persisted sparse instrument state (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentsState {
    /// Instruments keyed by id.
    #[serde(default)]
    pub instruments: BTreeMap<String, Instrument>,
    /// Next instrument serial.
    #[serde(default = "one")]
    pub next_serial: u64,
    /// Bounded event log.
    #[serde(default)]
    pub events: Vec<InstrumentEvent>,
    /// Next event id.
    #[serde(default = "one")]
    pub next_event_id: u64,
    /// Cumulative settled instruments.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub settled_count: u64,
    /// Cumulative voided instruments.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub void_count: u64,
    /// Cumulative gross volume.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_volume_cents: i64,
    /// Cumulative fees routed to the house.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_fees_cents: i64,
    /// Cumulative payouts to holders.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_payouts_cents: i64,
    /// Cumulative residual returned to issuers.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_issuer_refunds_cents: i64,
    /// Cumulative unpaid shortfall (should remain zero under solvency caps).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_unpaid_cents: i64,
}

impl Default for InstrumentsState {
    fn default() -> Self {
        Self {
            instruments: BTreeMap::new(),
            next_serial: 1,
            events: Vec::new(),
            next_event_id: 1,
            settled_count: 0,
            void_count: 0,
            total_volume_cents: 0,
            total_fees_cents: 0,
            total_payouts_cents: 0,
            total_issuer_refunds_cents: 0,
            total_unpaid_cents: 0,
        }
    }
}

impl InstrumentsState {
    /// Whether no instrument state/counters have been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.instruments.is_empty()
            && self.events.is_empty()
            && self.next_serial <= 1
            && self.next_event_id <= 1
            && self.settled_count == 0
            && self.void_count == 0
            && self.total_volume_cents == 0
            && self.total_fees_cents == 0
            && self.total_payouts_cents == 0
            && self.total_issuer_refunds_cents == 0
            && self.total_unpaid_cents == 0
    }

    pub(super) fn clamp_caps(&mut self, max_instruments: usize) -> Result<(), WorldError> {
        if self.next_serial == 0 {
            self.next_serial = 1;
        }
        if self.next_event_id == 0 {
            self.next_event_id = 1;
        }
        if self.events.len() > MAX_INSTRUMENT_EVENTS {
            let overflow = self.events.len() - MAX_INSTRUMENT_EVENTS;
            self.events.drain(0..overflow);
        }
        while self.instruments.len() > max_instruments {
            let victim = self
                .instruments
                .iter()
                .filter(|(_, instrument)| !instrument.status.is_open())
                .min_by(|(left_id, left), (right_id, right)| {
                    left.settled_at_ms
                        .unwrap_or(i64::MAX)
                        .cmp(&right.settled_at_ms.unwrap_or(i64::MAX))
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                return Err(WorldError::Snapshot(format!(
                    "snapshot has {} open instruments exceeding cap {max_instruments}",
                    self.instruments.len()
                )));
            };
            self.instruments.remove(&victim);
        }
        for instrument in self.instruments.values_mut() {
            instrument.price_yes_cents = instrument.price_yes_cents.clamp(0, 100);
            instrument.last_price_cents = instrument.last_price_cents.clamp(0, 100);
            instrument.fee_bps = instrument.fee_bps.clamp(0, 10_000);
            instrument.collateral_cents = instrument.collateral_cents.max(0);
            instrument.pool_cash_cents = instrument.pool_cash_cents.max(0);
            if instrument.price_history.len() > MAX_INSTRUMENT_PRICE_HISTORY {
                let overflow = instrument.price_history.len() - MAX_INSTRUMENT_PRICE_HISTORY;
                instrument.price_history.drain(0..overflow);
            }
            // Hydration only drops empty placeholder positions; any remaining
            // non-empty positions beyond the hard cap fail closed instead of
            // silently deleting escrow liabilities.
            instrument
                .positions
                .retain(|_, position| !position.is_empty());
            if instrument.positions.len() > MAX_INSTRUMENT_POSITIONS {
                return Err(WorldError::Snapshot(format!(
                    "instrument `{}` has {} positions exceeding cap {MAX_INSTRUMENT_POSITIONS}",
                    instrument.id,
                    instrument.positions.len()
                )));
            }
        }
        Ok(())
    }
}

/// Trade request for one instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InstrumentTradeRequest {
    /// Target instrument id.
    pub instrument_id: String,
    /// `yes` or `no`.
    pub side: String,
    /// `buy` or `sell`.
    pub action: String,
    /// Buy spend into the pool in cents (fee added on top).
    #[serde(default)]
    pub amount_cents: Option<i64>,
    /// Sell quantity in micro-shares.
    #[serde(default)]
    pub shares_micro: Option<u64>,
    /// Sell the whole held position.
    #[serde(default)]
    pub sell_all: bool,
}

/// Instrument trade preview/result fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentTradePreview {
    /// Instrument id.
    pub instrument_id: String,
    /// Outcome side.
    pub side: OutcomeSide,
    /// Action (`buy`/`sell`).
    pub action: String,
    /// Buy amount in cents (`0` for sells).
    pub amount_cents: i64,
    /// Shares bought/sold in micro-shares.
    pub shares_micro: u64,
    /// Average execution price scaled like prediction preview (0 when n/a).
    pub avg_price_cents: i64,
    /// Fee in cents.
    pub fee_cents: i64,
    /// Total debit (amount + fee) for buys.
    pub total_debit_cents: i64,
    /// Net credit for sells.
    pub net_credit_cents: i64,
    /// New YES price after trade.
    pub new_price_yes_cents: i64,
    /// Maximum payout in cents.
    pub max_payout_cents: i64,
    /// Balance after in cents.
    pub balance_after_cents: i64,
    /// Position cost after in cents.
    pub position_cost_after_cents: i64,
    /// Per-actor position cap in cents.
    pub cap_cents: i64,
}

/// Executed instrument trade result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentTradeResult {
    /// Preview with post-trade values.
    pub preview: InstrumentTradePreview,
    /// Bounded event record.
    pub event: InstrumentEvent,
    /// Realized `PnL` in cents.
    pub realized_pnl_cents: i64,
    /// Position after trade.
    pub position: InstrumentPosition,
    /// Balance after trade in cents.
    pub balance_cents: i64,
    /// Instrument after trade.
    pub instrument: Instrument,
}

/// Deterministic instrument resolution result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstrumentResolution {
    /// Resolves YES.
    Yes,
    /// Resolves NO.
    No,
    /// Voids with a reason (cost basis refunded from escrow).
    Void(String),
}
