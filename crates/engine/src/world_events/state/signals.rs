//! Persisted bounded state for heterogeneous public signal diffusion (T53).
//!
//! Signals are published with a reveal tick and fanned out deterministically
//! to active agents with per-agent delay, attention weight and private noise.
//! All collections are strictly capped so snapshots stay bounded; pending
//! deliveries carry their own payload so pruned signal records can never leak
//! future information or resurrect stale deliveries.

use serde::{Deserialize, Serialize};

/// Hard cap on retained signal records (history + pending fan-out).
pub const MAX_SIGNAL_RECORDS: usize = 512;
/// Hard cap on pending per-agent deliveries.
pub const MAX_SIGNAL_DELIVERIES: usize = 4_096;
/// Hard cap on per-signal fanned-out recipients.
pub const MAX_SIGNAL_RECIPIENTS_HARD: usize = 512;
/// Hard cap on delivered signal queue entries retained per agent.
pub const MAX_SIGNAL_ATTENTION_PER_AGENT: usize = 32;
/// Maximum UTF-8 bytes retained for a signal source id.
pub const MAX_SIGNAL_SOURCE_LEN: usize = 96;

/// Public signal stream originating a diffusion record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SignalStream {
    /// Flash/macro/world/boom event reveal.
    #[default]
    Event,
    /// Newsroom article / daily headline.
    News,
    /// Analyst consensus or forecast update.
    Analyst,
    /// Wire feed entry.
    Wire,
    /// Rumor or rumor verdict.
    Rumor,
}

impl SignalStream {
    /// Stable lowercase stream key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::News => "news",
            Self::Analyst => "analyst",
            Self::Wire => "wire",
            Self::Rumor => "rumor",
        }
    }
}

/// One bounded signal published into the diffusion board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalRecord {
    /// Monotonic signal serial.
    pub id: u64,
    /// Originating stream.
    pub stream: SignalStream,
    /// Bounded source identifier (event/news/wire/rumor/analyst id).
    pub source_id: String,
    /// Affected SKU, when the signal is SKU-scoped.
    #[serde(default)]
    pub sku: Option<String>,
    /// Affected category, when the signal is category-scoped.
    #[serde(default)]
    pub category: Option<String>,
    /// Signed base signal in bps (clamped to ±2 000).
    pub delta_bps: i64,
    /// Signal attention strength in bps (0..=10 000).
    pub attention_bps: i64,
    /// Source credibility in bps (0..=10 000).
    pub credibility_bps: i64,
    /// Game tick when the signal record was created.
    pub published_tick: u64,
    /// First game tick at which the signal may be revealed/delivered.
    pub reveal_tick: u64,
    /// Game tick when undelivered fan-out expires.
    pub expires_tick: u64,
    /// Whether recipients were already fanned out.
    #[serde(default)]
    pub fanout_done: bool,
}

/// One pending per-agent delivery with deterministic delay/noise applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalDelivery {
    /// Source signal serial.
    pub signal_id: u64,
    /// Originating stream.
    pub stream: SignalStream,
    /// Destination firm id.
    pub firm_id: String,
    /// Affected SKU (always non-empty for deliveries).
    pub sku: String,
    /// Signed interpreted delta in bps (clamped to ±2 000).
    pub delta_bps: i64,
    /// Attention weight in bps (0..=10 000) used for ordering/caps.
    pub attention_bps: i64,
    /// Game tick when the delivery becomes available.
    pub deliver_tick: u64,
    /// Game tick when the delivery expires undelivered.
    pub expires_tick: u64,
}

/// Persisted bounded signal diffusion board stored on [`super::WorldEventsState`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalBoardState {
    /// Next signal serial.
    #[serde(default = "one")]
    pub next_signal_id: u64,
    /// Bounded retained signal records oldest-first.
    #[serde(default)]
    pub signals: Vec<SignalRecord>,
    /// Pending per-agent deliveries, deterministically ordered/capped.
    #[serde(default)]
    pub deliveries: Vec<SignalDelivery>,
    /// Cumulative delivered signals.
    #[serde(default)]
    pub delivered_count: u64,
    /// Cumulative dropped deliveries/signals (bounded caps/no recipients/expiry).
    #[serde(default)]
    pub dropped_count: u64,
    /// Last diffusion tick processed (idempotency guard).
    #[serde(default)]
    pub last_tick: Option<u64>,
    /// Bounded-routing candidate visits in the last processed tick.
    #[serde(default)]
    pub last_tick_route_visits: u64,
    /// Delivery records created by fan-out in the last processed tick.
    #[serde(default)]
    pub last_tick_deliveries_created: u64,
    /// Delivery records delivered to agents in the last processed tick.
    #[serde(default)]
    pub last_tick_deliveries_delivered: u64,
}

const fn one() -> u64 {
    1
}

impl Default for SignalBoardState {
    fn default() -> Self {
        Self {
            next_signal_id: 1,
            signals: Vec::new(),
            deliveries: Vec::new(),
            delivered_count: 0,
            dropped_count: 0,
            last_tick: None,
            last_tick_route_visits: 0,
            last_tick_deliveries_created: 0,
            last_tick_deliveries_delivered: 0,
        }
    }
}

/// Public read view of one revealed signal (never includes unrevealed signals).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalView {
    pub id: u64,
    pub stream: SignalStream,
    pub source_id: String,
    pub sku: Option<String>,
    pub category: Option<String>,
    pub delta_bps: i64,
    pub attention_bps: i64,
    pub credibility_bps: i64,
    pub published_tick: u64,
    pub reveal_tick: u64,
    pub expires_tick: u64,
}

/// Public bounded diffusion overview for API/read models and tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SignalBoardOverview {
    /// Signals currently retained (all, including unrevealed).
    pub retained_signals: usize,
    /// Revealed signal records exposed below.
    pub revealed_signals_count: usize,
    /// Pending per-agent deliveries.
    pub pending_deliveries: usize,
    /// Cumulative delivered count.
    pub delivered_count: u64,
    /// Cumulative dropped count.
    pub dropped_count: u64,
    /// Last processed diffusion tick.
    pub last_tick: Option<u64>,
    /// Bounded-routing candidate visits in the last processed tick.
    #[serde(default)]
    pub last_tick_route_visits: u64,
    /// Delivery records created by fan-out in the last processed tick.
    #[serde(default)]
    pub last_tick_deliveries_created: u64,
    /// Delivery records delivered to agents in the last processed tick.
    #[serde(default)]
    pub last_tick_deliveries_delivered: u64,
    /// Most recent revealed signals (bounded to 16).
    pub recent_signals: Vec<SignalView>,
}
