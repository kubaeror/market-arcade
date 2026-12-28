//! Market Impact Bus (MIB): typed deterministic signals emitted by every
//! public mechanic and consumed by price/FVM, bots, newsroom and progression.
//!
//! Signals emitted during a command or tick are buffered in `pending`; the
//! deterministic tick collector drains them into `collected` (bounded history)
//! and returns the batch to subscribers. Quiet Desk signals never include a
//! public print.

use serde::{Deserialize, Serialize};

use domain::enums::{Venue, Wallet};

use crate::market::OrderSide;

/// Bounded number of collected MIB signals retained in the snapshot.
pub const MAX_COLLECTED_SIGNALS: usize = 10_000;

/// Typed Market Impact Bus signal (design §5.7 + plan §0.2 vocabulary).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MibSignal {
    /// A public trade print was appended to the Global Tape.
    TapePrint {
        /// Global Tape entry id.
        entry_id: u64,
        /// Optional internal trade id.
        #[serde(default)]
        trade_id: Option<u64>,
        /// Traded SKU.
        sku: String,
        /// Units traded.
        qty: u64,
        /// Unit price in cents.
        unit_price_cents: i64,
        /// Gross notional in cents.
        gross_cents: i64,
        /// Venue of the print.
        venue: Venue,
        /// Buyer actor/profile id.
        buyer_id: String,
        /// Seller actor/profile id.
        seller_id: String,
        /// Aggressor side when known.
        #[serde(default)]
        side: Option<OrderSide>,
        /// Whether the print crossed the big-print threshold.
        big_print: bool,
        /// Seller fee in cents.
        #[serde(default)]
        fee_cents: i64,
        /// Related taker order id.
        #[serde(default)]
        related_order_id: Option<String>,
        /// Related maker order id.
        #[serde(default)]
        related_maker_order_id: Option<String>,
    },
    /// Supply/available-float changed (listings, fills, containers, redemptions).
    SupplyChange {
        /// Affected SKU.
        sku: String,
        /// Signed quantity delta.
        delta_qty: i64,
        /// Source mechanic (`market_fill`, `container_open`, …).
        source: String,
        /// Optional related entity id.
        #[serde(default)]
        related_id: Option<String>,
    },
    /// Demand signal (buy fills, wanted ads, quest demand, promos).
    DemandSignal {
        /// Optional SKU target (category/collection signals may be broader).
        #[serde(default)]
        sku: Option<String>,
        /// Units demanded.
        #[serde(default)]
        qty: u64,
        /// Gross notional in cents.
        #[serde(default)]
        gross_cents: i64,
        /// Order side of the aggressor when applicable.
        #[serde(default)]
        side: Option<OrderSide>,
        /// Source mechanic.
        source: String,
        /// Strength in bps (bounded by emitters).
        #[serde(default)]
        strength_bps: i64,
    },
    /// Cash moved between profiles/actors and the house or external world.
    CapitalFlow {
        /// Profile/actor id when applicable.
        #[serde(default)]
        profile_id: Option<String>,
        /// Wallet that moved.
        wallet: Wallet,
        /// Signed amount in cents.
        amount_cents: i64,
        /// `inflow` or `outflow`.
        direction: String,
        /// Source mechanic.
        source: String,
    },
    /// Attention/hype signal (big prints, unboxing hits, newsroom, events).
    AttentionSignal {
        /// Optional SKU target.
        #[serde(default)]
        sku: Option<String>,
        /// Attention score in bps.
        score_bps: i64,
        /// Reason tag.
        reason: String,
        /// Optional related entity id.
        #[serde(default)]
        related_id: Option<String>,
    },
    /// Delayed Quiet Desk leak signal (never a transactional print).
    LeakSignal {
        /// Optional profile involved.
        #[serde(default)]
        profile_id: Option<String>,
        /// Optional affected SKU.
        #[serde(default)]
        sku: Option<String>,
        /// Severity in bps.
        severity_bps: i64,
        /// Source mechanic.
        source: String,
        /// Optional related entity id.
        #[serde(default)]
        related_id: Option<String>,
    },
    /// Rumor signal with credibility and direction.
    RumorSignal {
        /// Optional affected SKU.
        #[serde(default)]
        sku: Option<String>,
        /// Credibility in bps.
        credibility_bps: i64,
        /// Signed direction (-1 bearish, +1 bullish, 0 neutral).
        direction: i64,
        /// Source mechanic.
        source: String,
        /// Optional related entity id.
        #[serde(default)]
        related_id: Option<String>,
    },
    /// External flow (house recapitalization, bot income, external demand,
    /// or an optional reference-price shock when `sku` + `delta_bps` are set).
    ExternalFlow {
        /// Optional profile/actor id.
        #[serde(default)]
        profile_id: Option<String>,
        /// Optional SKU target for a reference shock.
        #[serde(default)]
        sku: Option<String>,
        /// Signed cash amount in cents.
        #[serde(default)]
        amount_cents: i64,
        /// Optional reference shock in bps (positive or negative).
        #[serde(default)]
        delta_bps: i64,
        /// Source mechanic.
        source: String,
    },
    /// Reputation/whale-watch signal.
    ReputationSignal {
        /// Optional profile/actor id.
        #[serde(default)]
        profile_id: Option<String>,
        /// Signed reputation delta.
        delta: i64,
        /// Reason tag.
        reason: String,
        /// Source mechanic.
        source: String,
    },
}

/// Buffered MIB state persisted in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MibState {
    /// Signals emitted since the last collector run.
    #[serde(default)]
    pub pending: Vec<MibSignal>,
    /// Bounded history of collected signals for subscribers/replay.
    #[serde(default)]
    pub collected: crate::chunked_vec::ChunkedVec<MibSignal>,
    /// Total emitted signal count (monotonic audit counter).
    #[serde(default)]
    pub total_emitted: u64,
}

impl MibState {
    /// Appends `signal` to the pending buffer.
    pub fn emit(&mut self, signal: MibSignal) {
        self.total_emitted = self.total_emitted.saturating_add(1);
        self.pending.push(signal);
    }

    /// Drains pending signals into bounded collected history and returns them.
    pub fn collect(&mut self) -> Vec<MibSignal> {
        let batch = std::mem::take(&mut self.pending);
        for signal in &batch {
            self.collected.push(signal.clone());
        }
        if self.collected.len() > MAX_COLLECTED_SIGNALS {
            let overflow = self.collected.len() - MAX_COLLECTED_SIGNALS;
            self.collected.remove_front(overflow);
        }
        batch
    }
}

impl crate::world::World {
    /// Emits a typed MIB signal into the deterministic buffer.
    pub fn emit_mib(&mut self, signal: MibSignal) {
        self.mib.emit(signal);
    }

    /// Runs the MIB tick collector and returns the drained batch.
    pub fn collect_mib_tick(&mut self) -> Vec<MibSignal> {
        self.mib.collect()
    }
}
