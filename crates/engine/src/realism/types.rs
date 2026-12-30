use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Hard caps for T56 state (config lowers these further).
pub const MAX_SPONSOR_CONTRACTS: usize = 512;
/// Maximum retained sponsor payment records.
pub const MAX_SPONSOR_PAYMENTS: usize = 2_048;
/// Maximum retained sponsor stories.
pub const MAX_SPONSOR_STORIES: usize = 256;
/// Maximum retained rumor cycles.
pub const MAX_RUMOR_CYCLES: usize = 2_048;
/// Maximum retained analyst track record views.
pub const MAX_ANALYST_TRACK_RECORDS: usize = 128;
/// Maximum retained negotiation records.
pub const MAX_NEGOTIATION_RECORDS: usize = 2_048;
/// Maximum retained durable per-ad negotiation round counters.
pub const MAX_NEGOTIATION_THREADS: usize = 512;
/// Maximum retained auction strategy events.
pub const MAX_AUCTION_EVENTS: usize = 512;
/// Maximum retained prediction participation records.
pub const MAX_PREDICTION_PARTICIPATION_RECORDS: usize = 2_048;
/// Maximum stored text bytes for realism records.
pub(super) const MAX_NOTE_CHARS: usize = 160;

// ---------------------------------------------------------------------------
// Sponsorship / ownership / league prize state and views
// ---------------------------------------------------------------------------

/// One sponsor/ownership/league-prize contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SponsorContract {
    /// Stable id (`sponsor_000001`).
    pub id: String,
    /// Monotonic serial.
    #[serde(default)]
    pub serial: u64,
    /// Sponsor actor/firm id or external sponsor (`external_sector`,
    /// `investor:<id>`).
    pub sponsor_id: String,
    /// Recipient firm/actor id or `league_leader` for a league prize.
    pub recipient_id: String,
    /// Resolved recipient actor once a league prize has been paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_recipient_id: Option<String>,
    /// `sponsorship`, `ownership_stake` or `league_prize`.
    pub kind: String,
    /// Payment amount per installment in cents.
    pub amount_cents: i64,
    /// Game ticks between installments.
    #[serde(default)]
    pub interval_ticks: u64,
    /// Contract duration in game ticks.
    pub duration_ticks: u64,
    /// Total installments planned.
    #[serde(default)]
    pub payments_total: u32,
    /// Installments paid.
    #[serde(default)]
    pub payments_made: u32,
    /// Cumulative paid cents.
    #[serde(default)]
    pub total_paid_cents: i64,
    /// Start game time.
    pub started_at_ms: i64,
    /// Next due payment game time.
    pub next_payment_at_ms: i64,
    /// Contract end game time.
    pub ends_at_ms: i64,
    /// `active`, `completed`, `expired` or `defaulted`.
    pub status: String,
    /// Season index when created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_index: Option<u64>,
    /// Last payment game time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_payment_at_ms: Option<i64>,
}

/// One bounded sponsor payment ledger record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SponsorPayment {
    /// Monotonic payment id.
    #[serde(default)]
    pub id: u64,
    /// Contract id.
    pub contract_id: String,
    /// Sponsor id.
    pub sponsor_id: String,
    /// Recipient actor id.
    pub recipient_actor_id: String,
    /// Amount in cents.
    pub amount_cents: i64,
    /// Whether the payment originated from a tracked external sponsor.
    #[serde(default)]
    pub external: bool,
    /// Contract kind.
    pub kind: String,
    /// Game time.
    pub at_ms: i64,
}

/// One bounded sponsor/league story entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SponsorStory {
    /// Monotonic story id.
    #[serde(default)]
    pub id: u64,
    /// Contract id.
    pub contract_id: String,
    /// Contract kind.
    pub kind: String,
    /// Public sponsor label.
    pub sponsor_label: String,
    /// Public recipient label.
    pub recipient_label: String,
    /// Plain safe summary with USD values.
    pub summary: String,
    /// Season index when created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_index: Option<u64>,
    /// Game time.
    pub at_ms: i64,
}

/// Public sponsor contract view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SponsorContractView {
    /// Stable id.
    pub id: String,
    /// Public sponsor label.
    pub sponsor_label: String,
    /// Public recipient label.
    pub recipient_label: String,
    /// Contract kind.
    pub kind: String,
    /// Amount per installment in cents.
    pub amount_cents: i64,
    /// Total installments planned.
    pub payments_total: u32,
    /// Installments paid.
    pub payments_made: u32,
    /// Cumulative paid cents.
    pub total_paid_cents: i64,
    /// Start game time.
    pub started_at_ms: i64,
    /// Next due payment game time.
    pub next_payment_at_ms: i64,
    /// End game time.
    pub ends_at_ms: i64,
    /// `active`, `completed`, `expired` or `defaulted`.
    pub status: String,
    /// Season index when created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_index: Option<u64>,
}

/// Public sponsor story view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SponsorStoryView {
    /// Story id.
    pub id: u64,
    /// Contract id.
    pub contract_id: String,
    /// Contract kind.
    pub kind: String,
    /// Public sponsor label.
    pub sponsor_label: String,
    /// Public recipient label.
    pub recipient_label: String,
    /// Summary text.
    pub summary: String,
    /// Season index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_index: Option<u64>,
    /// Game time.
    pub at_ms: i64,
}

/// Persisted sponsorship state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SponsorshipState {
    #[serde(default)]
    pub next_contract_serial: u64,
    #[serde(default)]
    pub next_payment_id: u64,
    #[serde(default)]
    pub next_story_id: u64,
    #[serde(default)]
    pub contracts: Vec<SponsorContract>,
    #[serde(default)]
    pub payments: Vec<SponsorPayment>,
    #[serde(default)]
    pub stories: Vec<SponsorStory>,
    #[serde(default)]
    pub total_paid_cents: i64,
    #[serde(default)]
    pub total_external_paid_cents: i64,
    #[serde(default)]
    pub total_payments: u64,
}

impl SponsorshipState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.next_contract_serial == 0
            && self.next_payment_id == 0
            && self.next_story_id == 0
            && self.contracts.is_empty()
            && self.payments.is_empty()
            && self.stories.is_empty()
            && self.total_paid_cents == 0
            && self.total_external_paid_cents == 0
            && self.total_payments == 0
    }
}

// ---------------------------------------------------------------------------
// Rumor cycles and analyst public track records
// ---------------------------------------------------------------------------

/// One bounded analyst rumor cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RumorCycleRecord {
    /// Cycle id (`rumor_cycle_000001`).
    pub id: String,
    /// Underlying `world_events.rumors` record id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rumor_id: Option<String>,
    /// Analyst firm attributed with the cycle, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyst_id: Option<String>,
    /// Template id.
    #[serde(default)]
    pub template_id: String,
    /// Topic.
    #[serde(default)]
    pub topic: String,
    /// Target SKU when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_sku: Option<String>,
    /// Credibility at open in bps.
    #[serde(default)]
    pub credibility_bps: i64,
    /// `open`, `confirmed`, `denied` or `expired`.
    #[serde(default)]
    pub status: String,
    /// Open game time.
    #[serde(default)]
    pub opened_at_ms: i64,
    /// Deterministic resolution due game time.
    #[serde(default)]
    pub resolves_at_ms: i64,
    /// Resolution game time when resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at_ms: Option<i64>,
    /// Public outcome signal in bps (`0` while open).
    #[serde(default)]
    pub outcome_bps: i64,
}

/// Persisted rumor cycle state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RumorCycleState {
    #[serde(default)]
    pub next_serial: u64,
    #[serde(default)]
    pub cycles: Vec<RumorCycleRecord>,
    #[serde(default)]
    pub last_tick: Option<u64>,
    #[serde(default)]
    pub last_open_tick: Option<u64>,
    #[serde(default)]
    pub total_opened: u64,
    #[serde(default)]
    pub total_resolved: u64,
    #[serde(default)]
    pub total_confirmed: u64,
    #[serde(default)]
    pub total_denied: u64,
}

impl RumorCycleState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.next_serial == 0
            && self.cycles.is_empty()
            && self.total_opened == 0
            && self.total_resolved == 0
            && self.total_confirmed == 0
            && self.total_denied == 0
    }
}

/// Public per-analyst forecast track record derived from T44 stats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AnalystTrackRecordView {
    /// Firm/analyst id.
    pub firm_id: String,
    /// Public display name.
    pub name: String,
    /// Forecasts issued.
    pub issued: u64,
    /// Pre-maturity updates.
    pub updates: u64,
    /// Forecasts evaluated at maturity.
    pub evaluated: u64,
    /// Directionally correct forecasts.
    pub correct: u64,
    /// Accuracy in bps (`0..=10_000`).
    pub accuracy_bps: i64,
    /// Skill score in bps (`0..=10_000`).
    pub score_bps: i64,
    /// Mean signed bias in bps.
    pub bias_bps: i64,
    /// Last evaluated tick when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_evaluated_tick: Option<u64>,
}

/// Public analyst track-record feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AnalystTrackRecordsView {
    /// Whether the T56 realism presentation layer is enabled.
    pub enabled: bool,
    /// Sorted per-analyst records (best score first).
    pub records: Vec<AnalystTrackRecordView>,
    /// Exact T44 aggregate forecast metrics (consumed, not duplicated).
    pub metrics: crate::sim::forecast::ForecastMetrics,
}

// ---------------------------------------------------------------------------
// Negotiation state
// ---------------------------------------------------------------------------

/// One bounded negotiation/counteroffer record across Exchange/Quiet/Wanted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NegotiationRecord {
    /// Stable id (`neg_000001`).
    pub id: String,
    /// Venue (`exchange`, `quiet`, `wanted`).
    pub venue: String,
    /// Root order/ad/deal id.
    pub root_id: String,
    /// Parent record/offer id when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Counter round (`1..=max_negotiation_rounds`).
    pub round: u32,
    /// Acting actor id.
    pub actor_id: String,
    /// Counterparty actor/poster id.
    pub counterparty_id: String,
    /// Proposed price per unit when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_per_unit_cents: Option<i64>,
    /// Quantity when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<u64>,
    /// `open`, `accepted`, `declined`, `settled`, `cancelled` or `expired`.
    pub status: String,
    /// Short note.
    #[serde(default)]
    pub note: String,
    /// Created game time.
    pub created_at_ms: i64,
    /// Last update game time.
    #[serde(default)]
    pub updated_at_ms: i64,
}

/// Public negotiation view row (raw actor ids replaced with public labels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NegotiationView {
    /// Negotiation id.
    pub id: String,
    /// Venue.
    pub venue: String,
    /// Root id.
    pub root_id: String,
    /// Round number.
    pub round: u32,
    /// Public actor label.
    pub actor_label: String,
    /// Public counterparty label.
    pub counterparty_label: String,
    /// Proposed price per unit when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_per_unit_cents: Option<i64>,
    /// Quantity when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<u64>,
    /// Status.
    pub status: String,
    /// Created game time.
    pub created_at_ms: i64,
    /// Updated game time.
    pub updated_at_ms: i64,
}

/// Persisted negotiation state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NegotiationState {
    #[serde(default)]
    pub next_serial: u64,
    #[serde(default)]
    pub records: Vec<NegotiationRecord>,
    /// Durable per-ad Wanted counter round counters, retained independently
    /// of bounded `records` eviction so round caps cannot reset.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wanted_rounds: BTreeMap<String, u32>,
    #[serde(default)]
    pub total_rounds: u64,
}

impl NegotiationState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.next_serial == 0
            && self.records.is_empty()
            && self.wanted_rounds.is_empty()
            && self.total_rounds == 0
    }
}

/// Outcome of accepting/declining a Wanted counteroffer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WantedNegotiationOutcome {
    /// Negotiation id.
    pub negotiation_id: String,
    /// Ad id.
    pub ad_id: String,
    /// Resulting negotiation status.
    pub status: String,
    /// Total cents paid to the seller when settled.
    pub paid_cents: i64,
    /// Units filled when settled.
    pub filled_units: u64,
}

// ---------------------------------------------------------------------------
// Auction strategy state
// ---------------------------------------------------------------------------

/// Deterministic auction bid plan (sniping/bid shading).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuctionBidPlan {
    /// Lot id.
    pub lot_id: String,
    /// Actor id (internal; public views use labels).
    pub actor_id: String,
    /// `snipe` or `shade`.
    pub strategy: String,
    /// Minimum acceptable next bid.
    pub min_bid_cents: i64,
    /// Planned bid.
    pub bid_cents: i64,
    /// Shading discount vs the reservation value in bps.
    pub shade_bps: i64,
    /// Whether the lot is inside the anti-snipe window.
    pub snipe_window: bool,
}

/// One bounded auction strategy event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuctionStrategyEvent {
    /// Monotonic event id.
    #[serde(default)]
    pub id: u64,
    /// Lot id.
    pub lot_id: String,
    /// Public bidder label.
    pub actor_label: String,
    /// Archetype key.
    pub archetype: String,
    /// `snipe` or `shade`.
    pub strategy: String,
    /// Bid cents.
    pub bid_cents: i64,
    /// Minimum bid at the time.
    pub min_bid_cents: i64,
    /// Shading bps.
    pub shade_bps: i64,
    /// Whether the bid landed in the anti-snipe window.
    pub snipe_window: bool,
    /// Game time.
    pub at_ms: i64,
}

/// Persisted auction strategy state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuctionStrategyState {
    #[serde(default)]
    pub next_event_id: u64,
    #[serde(default)]
    pub events: Vec<AuctionStrategyEvent>,
    #[serde(default)]
    pub last_tick: Option<u64>,
    #[serde(default)]
    pub total_bids: u64,
}

impl AuctionStrategyState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.next_event_id == 0 && self.events.is_empty() && self.total_bids == 0
    }
}

// ---------------------------------------------------------------------------
// Prediction depth state
// ---------------------------------------------------------------------------

/// Persisted prediction participation aggregate for one market/archetype.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionParticipationRecord {
    /// Market id.
    pub market_id: String,
    /// Archetype key.
    pub archetype: String,
    /// Trade count.
    #[serde(default)]
    pub trades: u64,
    /// Traded notional cents.
    #[serde(default)]
    pub volume_cents: i64,
    /// Distinct participating actors.
    #[serde(default)]
    pub unique_actors: u32,
    /// Last trade game time.
    #[serde(default)]
    pub last_trade_ms: i64,
    /// Running sum of absolute edge in bps (internal).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub sum_abs_edge_bps: u64,
    /// Current information score in bps (`0..=10_000`).
    #[serde(default)]
    pub information_score_bps: i64,
    /// Bounded participant actor ids (internal; never exposed in views).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actor_ids: Vec<String>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

/// Public prediction participation row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionParticipationView {
    /// Market id.
    pub market_id: String,
    /// Archetype key.
    pub archetype: String,
    /// Trade count.
    pub trades: u64,
    /// Traded notional cents.
    pub volume_cents: i64,
    /// Distinct participating actors.
    pub unique_actors: u32,
    /// Information score in bps.
    pub information_score_bps: i64,
    /// Last trade game time.
    pub last_trade_ms: i64,
}

/// Persisted prediction depth state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionDepthState {
    #[serde(default)]
    pub records: Vec<PredictionParticipationRecord>,
    #[serde(default)]
    pub total_trades: u64,
    #[serde(default)]
    pub total_volume_cents: i64,
}

impl PredictionDepthState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty() && self.total_trades == 0 && self.total_volume_cents == 0
    }
}

/// Public prediction depth view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PredictionDepthView {
    /// Whether prediction depth tracking is enabled.
    pub enabled: bool,
    /// Participation rows (bounded).
    pub records: Vec<PredictionParticipationView>,
    /// Distinct tracked archetypes.
    pub tracked_archetypes: usize,
    /// Total trades tracked.
    pub total_trades: u64,
    /// Total tracked volume cents.
    pub total_volume_cents: i64,
}

// ---------------------------------------------------------------------------
// Root realism state and overview view
// ---------------------------------------------------------------------------

/// Persisted sparse T56 realism state (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RealismState {
    #[serde(default, skip_serializing_if = "SponsorshipState::is_empty")]
    pub sponsorships: SponsorshipState,
    #[serde(default, skip_serializing_if = "RumorCycleState::is_empty")]
    pub rumor_cycles: RumorCycleState,
    #[serde(default, skip_serializing_if = "NegotiationState::is_empty")]
    pub negotiations: NegotiationState,
    #[serde(default, skip_serializing_if = "AuctionStrategyState::is_empty")]
    pub auction: AuctionStrategyState,
    #[serde(default, skip_serializing_if = "PredictionDepthState::is_empty")]
    pub prediction_depth: PredictionDepthState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tick: Option<u64>,
}

impl RealismState {
    /// Whether no T56 state has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sponsorships.is_empty()
            && self.rumor_cycles.is_empty()
            && self.negotiations.is_empty()
            && self.auction.is_empty()
            && self.prediction_depth.is_empty()
    }
}

/// Public overview consumed by `/api/realism/overview` and profile views.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RealismOverviewView {
    /// Whether T56 realism is enabled.
    pub enabled: bool,
    /// Public sponsor contract views.
    pub sponsor_contracts: Vec<SponsorContractView>,
    /// Public sponsor stories.
    pub sponsor_stories: Vec<SponsorStoryView>,
    /// Cumulative internal + external sponsor payments.
    pub total_sponsor_paid_cents: i64,
    /// Cumulative tracked external sponsor funding.
    pub total_external_sponsor_cents: i64,
    /// Public analyst track records.
    pub track_records: AnalystTrackRecordsView,
    /// Public rumor cycle rows.
    pub rumor_cycles: Vec<RumorCycleRecord>,
    /// Public negotiation rows.
    pub negotiations: Vec<NegotiationView>,
    /// Cumulative negotiation rounds.
    pub negotiation_rounds: u64,
    /// Public auction strategy events.
    pub auction_events: Vec<AuctionStrategyEvent>,
    /// Public prediction depth view.
    pub prediction_depth: PredictionDepthView,
}
