//! Task T56 P1 realism systems: sponsor/ownership/league-prize contracts with
//! conserved ledger flows, public analyst forecast track records and bounded
//! rumor cycles consuming T44 metrics, negotiation/counteroffer depth on
//! Exchange/Quiet/Wanted, auction sniping/bid shading and prediction
//! participation/information scoring across agent archetypes.
//!
//! The module is config-gated (`simulation.realism.enabled = false` by
//! default). All state is sparse, capped and omitted from snapshots while
//! empty; disabled worlds behave exactly like legacy snapshots. No OS RNG,
//! wall clock, network or floats are used: everything is deterministic from
//! seed, persisted game time and existing ledger/account state.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use domain::enums::Wallet;
use domain::rng::splitmix64;

use crate::economy::transfers::{post_transfer_cross, public_actor_label};
use crate::economy::{
    EXTERNAL_SECTOR_ACTOR, ExternalFundingKind, fund_external_contribution_with_ledger,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::progression::time::{day_index, week_index};
use crate::valuation::mul_div_sat;
use crate::world::World;
use crate::world_events::news::ArticleDraft;
use crate::world_events::state::SignalStream;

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
const MAX_NOTE_CHARS: usize = 160;

fn truncate_chars(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn rumor_event_matches_cycle(
    event: &crate::world_events::state::WorldEvent,
    cycle: &RumorCycleRecord,
    expected_kind: &str,
    now_ms: i64,
) -> bool {
    if event.kind != expected_kind
        || event.start_at_ms < cycle.opened_at_ms
        || event.start_at_ms > now_ms
    {
        return false;
    }
    if let Some(rumor_id) = event
        .params
        .get("rumor_id")
        .and_then(serde_json::Value::as_str)
    {
        return cycle.rumor_id.as_deref() == Some(rumor_id);
    }
    if let Some(target_sku) = event
        .params
        .get("target_sku")
        .and_then(serde_json::Value::as_str)
    {
        return cycle.target_sku.as_deref() == Some(target_sku);
    }
    cycle
        .target_sku
        .as_deref()
        .is_some_and(|sku| event.targets.iter().any(|target| target == sku))
}

fn signed_bps(seed: u64, label: &str, key: &str, bound: i64) -> i64 {
    if bound <= 0 {
        return 0;
    }
    let mixed = splitmix64(seed ^ fnv1a(label.as_bytes()) ^ fnv1a(key.as_bytes()).rotate_left(17));
    let span = u64::try_from(bound.saturating_mul(2).saturating_add(1)).unwrap_or(1);
    i64::try_from(mixed % span.max(1)).unwrap_or(0) - bound
}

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

// ---------------------------------------------------------------------------
// World methods
// ---------------------------------------------------------------------------

impl World {
    /// Whether T56 realism systems are enabled.
    #[must_use]
    pub fn realism_enabled(&self) -> bool {
        self.rules.simulation.realism.enabled
    }

    fn clear_disabled_realism(&mut self) {
        if self.realism_enabled() {
            return;
        }
        if !self.realism.is_empty() {
            self.realism = RealismState::default().into();
            self.revision = self.revision.saturating_add(1);
        }
    }

    fn realism_label(&self, id: &str) -> String {
        if id == "league_leader" {
            return "League leader".to_string();
        }
        if id == EXTERNAL_SECTOR_ACTOR {
            return "External sector".to_string();
        }
        if id.starts_with("investor:") {
            return "External investor".to_string();
        }
        if let Some(firm) = self.bots.bots.get(id) {
            return firm.name.clone();
        }
        if let Some(former) = self.bots.former_agents.get(id) {
            return former.name.clone();
        }
        if let Some(profile) = self.profile(id) {
            return profile.name.clone();
        }
        public_actor_label(self, id)
    }

    fn resolve_recipient_actor_for(&self, recipient_id: &str, now_ms: i64) -> Option<String> {
        if recipient_id == "league_leader" {
            return self.league_leader_actor(now_ms);
        }
        if self.profile(recipient_id).is_some() {
            return Some(recipient_id.to_string());
        }
        if let Some(actor) = self.firm_actor_id(recipient_id) {
            return Some(actor);
        }
        if self.venue_accounts.accounts.contains_key(recipient_id) {
            return Some(recipient_id.to_string());
        }
        None
    }

    fn resolve_sponsor_actor(&self, sponsor_id: &str) -> Option<String> {
        if self.profile(sponsor_id).is_some() {
            return Some(sponsor_id.to_string());
        }
        if let Some(actor) = self.firm_actor_id(sponsor_id) {
            return Some(actor);
        }
        if self.venue_accounts.accounts.contains_key(sponsor_id) {
            return Some(sponsor_id.to_string());
        }
        None
    }

    fn is_external_sponsor(sponsor_id: &str) -> bool {
        sponsor_id == EXTERNAL_SECTOR_ACTOR || sponsor_id.starts_with("investor:")
    }

    fn league_leader_actor(&self, now_ms: i64) -> Option<String> {
        let week = week_index(now_ms);
        let tables = self.league_current_tables(week, now_ms);
        let mut best: Option<(i64, String, String)> = None;
        for table in tables {
            for row in table.rows {
                if row.status != "active" {
                    continue;
                }
                let key = (
                    row.score_cents,
                    row.participant_id.clone(),
                    row.participant_type,
                );
                if best
                    .as_ref()
                    .is_none_or(|(score, id, _)| key.0 > *score || (key.0 == *score && key.1 < *id))
                {
                    best = Some(key);
                }
            }
        }
        let (_, participant_id, participant_type) = best?;
        if participant_type == "profile" {
            self.profile(&participant_id).map(|_| participant_id)
        } else {
            self.firm_actor_id(&participant_id)
        }
    }

    fn push_sponsor_story(
        &mut self,
        contract: &SponsorContract,
        sponsor_label: &str,
        recipient_label: &str,
        summary: &str,
        now_ms: i64,
    ) {
        let cfg = self.rules.simulation.realism.clone();
        let id = self.realism.sponsorships.next_story_id.max(1);
        self.realism.sponsorships.next_story_id = id.saturating_add(1);
        self.realism.sponsorships.stories.push(SponsorStory {
            id,
            contract_id: contract.id.clone(),
            kind: contract.kind.clone(),
            sponsor_label: sponsor_label.to_string(),
            recipient_label: recipient_label.to_string(),
            summary: truncate_chars(summary, 240),
            season_index: contract.season_index,
            at_ms: now_ms,
        });
        let cap = usize::try_from(cfg.max_sponsor_stories)
            .unwrap_or(MAX_SPONSOR_STORIES)
            .min(MAX_SPONSOR_STORIES);
        if self.realism.sponsorships.stories.len() > cap {
            let overflow = self.realism.sponsorships.stories.len() - cap;
            self.realism.sponsorships.stories.drain(0..overflow);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_sponsor_payment(
        &mut self,
        contract: &SponsorContract,
        recipient_actor: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        let amount = contract.amount_cents;
        if amount <= 0 {
            return Err(WorldError::RealismRuleViolation(
                "sponsor payment amount must be positive".to_string(),
            ));
        }
        let sponsor = contract.sponsor_id.trim();
        if Self::is_external_sponsor(sponsor) {
            let note = match contract.kind.as_str() {
                "league_prize" => "External league prize funding",
                "ownership_stake" => "External ownership stake funding",
                _ => "External sponsorship payment",
            };
            fund_external_contribution_with_ledger(
                self,
                recipient_actor,
                Wallet::Vault,
                amount,
                ExternalFundingKind::Sponsorship,
                LedgerKind::ExternalFlow,
                Some(format!("{}:{}", contract.kind, contract.id)),
                note,
                now_ms,
            )?;
            return Ok(());
        }
        let Some(sponsor_actor) = self.resolve_sponsor_actor(sponsor) else {
            return Err(WorldError::ProfileNotFound);
        };
        if sponsor_actor == recipient_actor {
            return Err(WorldError::RealismRuleViolation(
                "sponsor and recipient must be distinct accounts".to_string(),
            ));
        }
        let (ledger_kind, note) = match contract.kind.as_str() {
            "league_prize" => (LedgerKind::LeaguePrize, "League prize payment"),
            "ownership_stake" => (LedgerKind::OwnershipStake, "Ownership stake funding"),
            _ => (LedgerKind::Sponsorship, "Sponsorship payment"),
        };
        let reference = Some(format!("{}:{}", contract.kind, contract.id));
        let mut remaining = amount;
        let available = self
            .venue_balance(&sponsor_actor, Wallet::Vault)
            .saturating_add(self.venue_balance(&sponsor_actor, Wallet::Market));
        if available < amount {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount,
                available_cents: available.max(0),
            });
        }
        for wallet in [Wallet::Vault, Wallet::Market] {
            if remaining <= 0 {
                break;
            }
            let balance = self.venue_balance(&sponsor_actor, wallet).max(0);
            let take = remaining.min(balance);
            if take <= 0 {
                continue;
            }
            post_transfer_cross(
                self,
                &sponsor_actor,
                wallet,
                recipient_actor,
                Wallet::Vault,
                take,
                ledger_kind,
                reference.clone(),
                note,
                now_ms,
            )?;
            remaining -= take;
        }
        if remaining > 0 {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount,
                available_cents: available.max(0),
            });
        }
        Ok(())
    }

    fn record_sponsor_payment(
        &mut self,
        contract: &mut SponsorContract,
        recipient_actor: &str,
        now_ms: i64,
    ) {
        let cfg = self.rules.simulation.realism.clone();
        let id = self.realism.sponsorships.next_payment_id.max(1);
        self.realism.sponsorships.next_payment_id = id.saturating_add(1);
        let external = Self::is_external_sponsor(&contract.sponsor_id);
        self.realism.sponsorships.payments.push(SponsorPayment {
            id,
            contract_id: contract.id.clone(),
            sponsor_id: contract.sponsor_id.clone(),
            recipient_actor_id: recipient_actor.to_string(),
            amount_cents: contract.amount_cents,
            external,
            kind: contract.kind.clone(),
            at_ms: now_ms,
        });
        let payment_cap = usize::try_from(cfg.max_sponsor_payments)
            .unwrap_or(MAX_SPONSOR_PAYMENTS)
            .min(MAX_SPONSOR_PAYMENTS);
        if self.realism.sponsorships.payments.len() > payment_cap {
            let overflow = self.realism.sponsorships.payments.len() - payment_cap;
            self.realism.sponsorships.payments.drain(0..overflow);
        }
        contract.payments_made = contract.payments_made.saturating_add(1);
        contract.total_paid_cents = contract
            .total_paid_cents
            .saturating_add(contract.amount_cents);
        contract.last_payment_at_ms = Some(now_ms);
        self.realism.sponsorships.total_paid_cents = self
            .realism
            .sponsorships
            .total_paid_cents
            .saturating_add(contract.amount_cents);
        if external {
            self.realism.sponsorships.total_external_paid_cents = self
                .realism
                .sponsorships
                .total_external_paid_cents
                .saturating_add(contract.amount_cents);
        }
        self.realism.sponsorships.total_payments =
            self.realism.sponsorships.total_payments.saturating_add(1);
    }

    /// Creates a sponsor/ownership/league-prize contract. The first
    /// installment is paid immediately for sponsorship/ownership contracts;
    /// league prizes settle once at contract expiry to the league leader (or
    /// an explicit recipient). All cash moves through real accounts or tracked
    /// external funding with ledger entries.
    ///
    /// # Errors
    ///
    /// Returns disabled, validation/cap, missing-account or insufficient-funds
    /// errors without mutating state.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn create_sponsor_contract(
        &mut self,
        sponsor_id: &str,
        recipient_id: &str,
        kind: &str,
        amount_cents: i64,
        interval_ticks: u64,
        duration_ticks: u64,
        now_ms: i64,
    ) -> Result<SponsorContract, WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.sponsorships_enabled {
            return Err(WorldError::RealismDisabled);
        }
        let cfg = self.rules.simulation.realism.clone();
        let kind = kind.trim().to_ascii_lowercase();
        if !matches!(
            kind.as_str(),
            "sponsorship" | "ownership_stake" | "league_prize"
        ) {
            return Err(WorldError::RealismRuleViolation(
                "kind must be sponsorship, ownership_stake or league_prize".to_string(),
            ));
        }
        if amount_cents <= 0 || amount_cents > cfg.max_sponsor_payment_cents {
            return Err(WorldError::RealismRuleViolation(format!(
                "amount must be within 1..={} cents",
                cfg.max_sponsor_payment_cents
            )));
        }
        if duration_ticks == 0 || duration_ticks > cfg.max_sponsor_duration_ticks {
            return Err(WorldError::RealismRuleViolation(format!(
                "duration_ticks must be within 1..={}",
                cfg.max_sponsor_duration_ticks
            )));
        }
        if interval_ticks == 0 {
            return Err(WorldError::RealismRuleViolation(
                "interval_ticks must be positive".to_string(),
            ));
        }
        let sponsor_id = sponsor_id.trim();
        let recipient_id = recipient_id.trim();
        if sponsor_id.is_empty() || recipient_id.is_empty() {
            return Err(WorldError::RealismRuleViolation(
                "sponsor and recipient must be non-empty".to_string(),
            ));
        }
        if !Self::is_external_sponsor(sponsor_id)
            && self.resolve_sponsor_actor(sponsor_id).is_none()
        {
            return Err(WorldError::ProfileNotFound);
        }
        if recipient_id == "league_leader" {
            if kind != "league_prize" {
                return Err(WorldError::RealismRuleViolation(
                    "league_leader recipient requires a league_prize contract".to_string(),
                ));
            }
        } else if self
            .resolve_recipient_actor_for(recipient_id, now_ms)
            .is_none()
        {
            return Err(WorldError::ProfileNotFound);
        }
        let contract_cap = usize::try_from(cfg.max_sponsor_contracts)
            .unwrap_or(MAX_SPONSOR_CONTRACTS)
            .min(MAX_SPONSOR_CONTRACTS);
        let prune_index = if self.realism.sponsorships.contracts.len() >= contract_cap {
            // Choose a finished contract to prune, but defer the mutation until
            // after any initial payment succeeds so errors leave state unchanged.
            if let Some(index) = self
                .realism
                .sponsorships
                .contracts
                .iter()
                .position(|contract| contract.status != "active")
            {
                Some(index)
            } else {
                return Err(WorldError::RealismRuleViolation(
                    "sponsor contract cap reached".to_string(),
                ));
            }
        } else {
            None
        };
        let tick_ms = self.rules.tick_ms.max(1);
        let series = if kind == "league_prize" {
            1u32
        } else {
            let count = duration_ticks / interval_ticks;
            u32::try_from(count.max(1)).unwrap_or(1)
        };
        let start_ms = now_ms.max(self.world_time_ms);
        let ends_at_ms = start_ms.saturating_add(
            i64::try_from(duration_ticks)
                .unwrap_or(i64::MAX / 2)
                .saturating_mul(tick_ms),
        );
        let interval_ms = i64::try_from(interval_ticks)
            .unwrap_or(i64::MAX / 2)
            .saturating_mul(tick_ms);
        let season_weeks = u64::from(self.rules.leagues.season_weeks.max(1));
        let season_index = Some(week_index(start_ms) / season_weeks);
        let serial = self.realism.sponsorships.next_contract_serial.max(1);
        let is_league_prize = kind == "league_prize";
        let mut contract = SponsorContract {
            id: format!("sponsor_{serial:06}"),
            serial,
            sponsor_id: sponsor_id.to_string(),
            recipient_id: recipient_id.to_string(),
            resolved_recipient_id: None,
            kind,
            amount_cents,
            interval_ticks,
            duration_ticks,
            payments_total: series,
            payments_made: 0,
            total_paid_cents: 0,
            started_at_ms: start_ms,
            next_payment_at_ms: if is_league_prize {
                ends_at_ms
            } else {
                start_ms.saturating_add(interval_ms)
            },
            ends_at_ms,
            status: "active".to_string(),
            season_index,
            last_payment_at_ms: None,
        };
        let sponsor_label = self.realism_label(&contract.sponsor_id);
        let recipient_label = if contract.recipient_id == "league_leader" {
            "League leader".to_string()
        } else {
            self.realism_label(&contract.recipient_id)
        };
        if contract.kind == "league_prize" {
            // Deferred single payment at expiry.
        } else {
            let recipient_actor = self
                .resolve_recipient_actor_for(&contract.recipient_id, start_ms)
                .ok_or(WorldError::ProfileNotFound)?;
            self.execute_sponsor_payment(&contract, &recipient_actor, start_ms)?;
            contract.resolved_recipient_id = Some(recipient_actor.clone());
            self.record_sponsor_payment(&mut contract, &recipient_actor, start_ms);
            if contract.payments_made >= contract.payments_total {
                contract.status = "completed".to_string();
            }
            self.push_sponsor_story(
                &contract,
                &sponsor_label,
                &recipient_label,
                &format!(
                    "{} contracted {} with {} — {} per installment, {} total.",
                    sponsor_label,
                    recipient_label,
                    contract.kind.replace('_', " "),
                    domain::format_usd_cents(contract.amount_cents),
                    domain::format_usd_cents(
                        contract
                            .amount_cents
                            .saturating_mul(i64::from(contract.payments_total))
                    )
                ),
                start_ms,
            );
        }
        if let Some(index) = prune_index
            && index < self.realism.sponsorships.contracts.len()
        {
            self.realism.sponsorships.contracts.remove(index);
        }
        self.realism.sponsorships.next_contract_serial = serial.saturating_add(1);
        let stored = contract.clone();
        self.realism.sponsorships.contracts.push(contract);
        self.revision = self.revision.saturating_add(1);
        Ok(stored)
    }

    /// Settles all due sponsor/ownership/league-prize installments. Returns
    /// the number of payments executed. Deterministic and safe to call on
    /// every tick or explicitly.
    #[allow(clippy::too_many_lines)]
    pub fn settle_sponsor_contracts(&mut self, now_ms: i64) -> usize {
        if !self.realism_enabled() || !self.rules.simulation.realism.sponsorships_enabled {
            return 0;
        }
        let cfg = self.rules.simulation.realism.clone();
        let mut due: Vec<SponsorContract> = self
            .realism
            .sponsorships
            .contracts
            .iter()
            .filter(|contract| {
                contract.status == "active"
                    && if contract.kind == "league_prize" {
                        now_ms >= contract.ends_at_ms
                    } else {
                        now_ms >= contract.next_payment_at_ms
                    }
            })
            .cloned()
            .collect();
        due.sort_by_key(|contract| contract.serial);
        let mut paid = 0usize;
        let mut changed = false;
        for mut contract in due {
            let Some(recipient_actor) =
                self.resolve_recipient_actor_for(&contract.recipient_id, now_ms)
            else {
                contract.status = "expired".to_string();
                let sponsor_label = self.realism_label(&contract.sponsor_id);
                let recipient_label = self.realism_label(&contract.recipient_id);
                self.push_sponsor_story(
                    &contract,
                    &sponsor_label,
                    &recipient_label,
                    &format!(
                        "League prize contract {} expired with no eligible recipient.",
                        contract.id
                    ),
                    now_ms,
                );
                self.replace_sponsor_contract(contract);
                changed = true;
                continue;
            };
            let tick_ms = self.rules.tick_ms.max(1);
            let interval_ms = i64::try_from(contract.interval_ticks)
                .unwrap_or(i64::MAX / 2)
                .saturating_mul(tick_ms);
            let mut payments_this_call = 0u32;
            loop {
                if contract.status != "active" {
                    break;
                }
                let due_now = if contract.kind == "league_prize" {
                    now_ms >= contract.ends_at_ms
                } else {
                    now_ms >= contract.next_payment_at_ms
                };
                if !due_now || payments_this_call >= 64 {
                    break;
                }
                match self.execute_sponsor_payment(&contract, &recipient_actor, now_ms) {
                    Ok(()) => {
                        let sponsor_label = self.realism_label(&contract.sponsor_id);
                        let recipient_label = self.realism_label(&recipient_actor);
                        contract.resolved_recipient_id = Some(recipient_actor.clone());
                        self.record_sponsor_payment(&mut contract, &recipient_actor, now_ms);
                        paid += 1;
                        changed = true;
                        payments_this_call += 1;
                        if contract.kind == "league_prize"
                            || contract.payments_made >= contract.payments_total
                        {
                            contract.status = "completed".to_string();
                            let summary = if contract.kind == "league_prize" {
                                format!(
                                    "{} awarded the {} league prize from {}.",
                                    recipient_label,
                                    domain::format_usd_cents(contract.amount_cents),
                                    sponsor_label
                                )
                            } else {
                                format!(
                                    "{} completed {} with {} ({} paid).",
                                    recipient_label,
                                    contract.kind.replace('_', " "),
                                    sponsor_label,
                                    domain::format_usd_cents(contract.total_paid_cents)
                                )
                            };
                            self.push_sponsor_story(
                                &contract,
                                &sponsor_label,
                                &recipient_label,
                                &summary,
                                now_ms,
                            );
                        } else {
                            contract.next_payment_at_ms =
                                contract.next_payment_at_ms.saturating_add(interval_ms);
                        }
                    }
                    Err(WorldError::InsufficientFunds { .. }) => {
                        contract.status = "defaulted".to_string();
                        let sponsor_label = self.realism_label(&contract.sponsor_id);
                        let recipient_label = self.realism_label(&recipient_actor);
                        self.push_sponsor_story(
                            &contract,
                            &sponsor_label,
                            &recipient_label,
                            &format!(
                                "Sponsor {} could not cover the next {} payment to {}.",
                                sponsor_label,
                                contract.kind.replace('_', " "),
                                recipient_label
                            ),
                            now_ms,
                        );
                        changed = true;
                        break;
                    }
                    Err(_) => {
                        contract.status = "defaulted".to_string();
                        changed = true;
                        break;
                    }
                }
            }
            if changed {
                self.replace_sponsor_contract(contract);
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        // Prune contracts beyond the configured cap deterministically.
        let cap = usize::try_from(cfg.max_sponsor_contracts)
            .unwrap_or(MAX_SPONSOR_CONTRACTS)
            .min(MAX_SPONSOR_CONTRACTS);
        while self.realism.sponsorships.contracts.len() > cap {
            let victim = self
                .realism
                .sponsorships
                .contracts
                .iter()
                .position(|contract| contract.status != "active")
                .unwrap_or(0);
            self.realism.sponsorships.contracts.remove(victim);
        }
        paid
    }

    fn replace_sponsor_contract(&mut self, contract: SponsorContract) {
        if let Some(existing) = self
            .realism
            .sponsorships
            .contracts
            .iter_mut()
            .find(|item| item.id == contract.id)
        {
            *existing = contract;
        }
    }

    /// Public sponsorship view.
    #[must_use]
    pub fn sponsorship_view(&self) -> (Vec<SponsorContractView>, Vec<SponsorStoryView>) {
        if !self.realism_enabled() {
            return (Vec::new(), Vec::new());
        }
        let contracts = self
            .realism
            .sponsorships
            .contracts
            .iter()
            .map(|contract| SponsorContractView {
                id: contract.id.clone(),
                sponsor_label: self.realism_label(&contract.sponsor_id),
                recipient_label: contract.resolved_recipient_id.as_deref().map_or_else(
                    || self.realism_label(&contract.recipient_id),
                    |actor| self.realism_label(actor),
                ),
                kind: contract.kind.clone(),
                amount_cents: contract.amount_cents,
                payments_total: contract.payments_total,
                payments_made: contract.payments_made,
                total_paid_cents: contract.total_paid_cents,
                started_at_ms: contract.started_at_ms,
                next_payment_at_ms: contract.next_payment_at_ms,
                ends_at_ms: contract.ends_at_ms,
                status: contract.status.clone(),
                season_index: contract.season_index,
            })
            .collect();
        let stories = self
            .realism
            .sponsorships
            .stories
            .iter()
            .map(|story| SponsorStoryView {
                id: story.id,
                contract_id: story.contract_id.clone(),
                kind: story.kind.clone(),
                sponsor_label: story.sponsor_label.clone(),
                recipient_label: story.recipient_label.clone(),
                summary: story.summary.clone(),
                season_index: story.season_index,
                at_ms: story.at_ms,
            })
            .collect();
        (contracts, stories)
    }

    /// Sponsor contracts involving a firm (recipient or resolved recipient).
    #[must_use]
    pub fn sponsor_contracts_for_firm(&self, firm_id: &str) -> Vec<SponsorContractView> {
        if !self.realism_enabled() {
            return Vec::new();
        }
        let canonical = self.canonical_firm_id(firm_id);
        let actor = self.firm_actor_id(&canonical);
        let (contracts, _) = self.sponsorship_view();
        contracts
            .into_iter()
            .filter(|view| {
                let contract = self
                    .realism
                    .sponsorships
                    .contracts
                    .iter()
                    .find(|item| item.id == view.id);
                contract.is_some_and(|item| {
                    item.recipient_id == canonical
                        || item.recipient_id == firm_id
                        || item.sponsor_id == canonical
                        || item.sponsor_id == firm_id
                        || actor.as_deref().is_some_and(|actor| {
                            item.resolved_recipient_id.as_deref() == Some(actor)
                        })
                })
            })
            .collect()
    }

    /// Public analyst track-record view consuming T44 forecast stats/metrics.
    #[must_use]
    pub fn analyst_track_records_view(&self) -> AnalystTrackRecordsView {
        if !self.realism_enabled() {
            return AnalystTrackRecordsView::default();
        }
        let mut records: Vec<AnalystTrackRecordView> = self
            .forecasts
            .stats
            .values()
            .map(|stats| {
                let accuracy_bps = if stats.evaluated > 0 {
                    i64::try_from(
                        u128::from(stats.correct.min(stats.evaluated)) * 10_000
                            / u128::from(stats.evaluated.max(1)),
                    )
                    .unwrap_or(0)
                    .clamp(0, 10_000)
                } else {
                    0
                };
                AnalystTrackRecordView {
                    firm_id: stats.firm_id.clone(),
                    name: self.realism_label(&stats.firm_id),
                    issued: stats.issued,
                    updates: stats.updates,
                    evaluated: stats.evaluated,
                    correct: stats.correct.min(stats.evaluated),
                    accuracy_bps,
                    score_bps: stats.score_bps.clamp(0, 10_000),
                    bias_bps: stats.bias_bps.clamp(-100_000, 100_000),
                    last_evaluated_tick: stats.last_evaluated_tick,
                }
            })
            .collect();
        records.sort_by(|a, b| {
            b.score_bps
                .cmp(&a.score_bps)
                .then_with(|| b.accuracy_bps.cmp(&a.accuracy_bps))
                .then_with(|| b.evaluated.cmp(&a.evaluated))
                .then_with(|| a.firm_id.cmp(&b.firm_id))
        });
        records.truncate(MAX_ANALYST_TRACK_RECORDS);
        AnalystTrackRecordsView {
            enabled: true,
            records,
            metrics: self.analyst_forecast_metrics(),
        }
    }

    fn choose_rumor_analyst(&self, serial: u64) -> Option<String> {
        let view = self.analyst_track_records_view();
        if !view.records.is_empty() {
            let span = u64::try_from(view.records.len()).unwrap_or(1);
            let index = usize::try_from(serial % span.max(1)).unwrap_or(0);
            return Some(view.records[index].firm_id.clone());
        }
        let mut analysts: Vec<String> = self
            .active_analyst_personas()
            .into_iter()
            .map(|persona| persona.id)
            .collect();
        analysts.sort();
        if analysts.is_empty() {
            return None;
        }
        let index =
            usize::try_from(serial % u64::try_from(analysts.len()).unwrap_or(1)).unwrap_or(0);
        analysts.get(index).cloned()
    }

    #[allow(clippy::too_many_lines)]
    fn run_rumor_cycles_tick(&mut self, now_ms: i64) {
        let cfg = self.rules.simulation.realism.clone();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.realism.rumor_cycles.last_tick == Some(tick) {
            return;
        }
        self.realism.rumor_cycles.last_tick = Some(tick);

        // Resolve due open cycles deterministically.
        let due_ids: Vec<String> = self
            .realism
            .rumor_cycles
            .cycles
            .iter()
            .filter(|cycle| cycle.status == "open" && cycle.resolves_at_ms <= now_ms)
            .map(|cycle| cycle.id.clone())
            .collect();
        for cycle_id in due_ids {
            let Some(cycle) = self
                .realism
                .rumor_cycles
                .cycles
                .iter()
                .find(|item| item.id == cycle_id)
                .cloned()
            else {
                continue;
            };
            let rumor_status = cycle.rumor_id.as_deref().and_then(|id| {
                self.world_events
                    .rumors
                    .iter()
                    .find(|rumor| rumor.id == id)
                    .map(|rumor| rumor.status.clone())
            });
            let outcome = match rumor_status.as_deref() {
                Some("confirmed") => "confirmed",
                Some("denied") => "denied",
                _ => {
                    let confirmed_event = self.world_events.events.iter().any(|event| {
                        rumor_event_matches_cycle(event, &cycle, "rumor_confirmed", now_ms)
                    });
                    let denied_event = self.world_events.events.iter().any(|event| {
                        rumor_event_matches_cycle(event, &cycle, "rumor_denied", now_ms)
                    });
                    if confirmed_event {
                        "confirmed"
                    } else if denied_event {
                        "denied"
                    } else {
                        let roll = splitmix64(
                            self.seed
                                ^ fnv1a(cycle.id.as_bytes())
                                ^ fnv1a(cycle.template_id.as_bytes()).rotate_left(11),
                        ) % 10_000;
                        if i64::try_from(roll).unwrap_or(5_000)
                            < cycle.credibility_bps.clamp(1_000, 9_000)
                        {
                            "confirmed"
                        } else {
                            "denied"
                        }
                    }
                }
            };
            let outcome_bps = if outcome == "confirmed" {
                (cycle.credibility_bps / 2).clamp(50, 1_500)
            } else {
                -(cycle.credibility_bps / 2).clamp(50, 1_500)
            };
            let target_sku = cycle.target_sku.clone();
            let topic = cycle.topic.clone();
            let credibility_bps = cycle.credibility_bps;
            let analyst_id = cycle.analyst_id.clone();
            if let Some(rumor_id) = cycle.rumor_id.as_deref()
                && let Some(rumor) = self
                    .world_events
                    .rumors
                    .iter_mut()
                    .find(|rumor| rumor.id == rumor_id)
                && rumor.status == "open"
            {
                rumor.status = outcome.to_string();
                rumor.resolved_at_ms = Some(now_ms);
            }
            let item_name = target_sku.as_deref().map_or_else(
                || "the market".to_string(),
                |sku| self.item_display_name(sku),
            );
            let headline = format!(
                "Rumor {}: {}",
                if outcome == "confirmed" {
                    "confirmed"
                } else {
                    "denied"
                },
                topic.replace('_', " ")
            );
            let body = format!(
                "The {topic} rumor around {item_name} resolved {outcome} at {} credibility ({} bps) on game day {}. Analyst attribution: {}.",
                cycle.credibility_bps,
                cycle.credibility_bps,
                day_index(now_ms),
                analyst_id
                    .as_deref()
                    .map_or_else(|| "unattributed".to_string(), |id| self.realism_label(id))
            );
            let article = self.insert_news_article(
                ArticleDraft {
                    category: if outcome == "confirmed" {
                        "updates"
                    } else {
                        "rumours"
                    }
                    .to_string(),
                    channel: "newsroom_headlines".to_string(),
                    section: Some("rumor_mill".to_string()),
                    headline,
                    lead: body.clone(),
                    body,
                    author_desk: "desk_opinion".to_string(),
                    related_skus: target_sku.iter().cloned().collect(),
                    rumor_id: cycle.rumor_id.clone(),
                    credibility: Some(
                        if outcome == "confirmed" {
                            "confirmed"
                        } else {
                            "denied"
                        }
                        .to_string(),
                    ),
                    credibility_bps: Some(credibility_bps),
                    is_rumor: true,
                    ..ArticleDraft::default()
                },
                now_ms,
            );
            if let Some(rumor_id) = cycle.rumor_id.as_deref()
                && let Some(rumor) = self
                    .world_events
                    .rumors
                    .iter_mut()
                    .find(|rumor| rumor.id == rumor_id)
            {
                rumor.article_id = Some(article.id.clone());
            }
            let category = target_sku
                .as_deref()
                .and_then(|sku| self.catalog.sku(sku).map(|meta| meta.category.clone()));
            let _ = self.publish_world_signal_at(
                now_ms,
                SignalStream::Rumor,
                &cycle.id,
                target_sku.as_deref(),
                category.as_deref(),
                outcome_bps,
                6_000,
                credibility_bps.clamp(0, 10_000),
                now_ms,
                96,
            );
            if let Some(stored) = self
                .realism
                .rumor_cycles
                .cycles
                .iter_mut()
                .find(|item| item.id == cycle.id)
            {
                stored.status = outcome.to_string();
                stored.resolved_at_ms = Some(now_ms);
                stored.outcome_bps = outcome_bps;
            }
            self.realism.rumor_cycles.total_resolved =
                self.realism.rumor_cycles.total_resolved.saturating_add(1);
            if outcome == "confirmed" {
                self.realism.rumor_cycles.total_confirmed =
                    self.realism.rumor_cycles.total_confirmed.saturating_add(1);
            } else {
                self.realism.rumor_cycles.total_denied =
                    self.realism.rumor_cycles.total_denied.saturating_add(1);
            }
            self.revision = self.revision.saturating_add(1);
        }

        // Open a new cycle on the configured cadence while below active cap.
        let interval = cfg.rumor_cycle_interval_ticks.max(1);
        let due_open = self
            .realism
            .rumor_cycles
            .last_open_tick
            .is_none_or(|last| tick.saturating_sub(last) >= interval);
        let open_count = self
            .realism
            .rumor_cycles
            .cycles
            .iter()
            .filter(|cycle| cycle.status == "open")
            .count();
        if due_open && open_count < usize::from(cfg.max_active_rumor_cycles.max(1)) {
            let templates = self.world_events.content.rumors.clone();
            if !templates.is_empty() {
                let serial = self.realism.rumor_cycles.next_serial.max(1);
                let index = usize::try_from(serial % u64::try_from(templates.len()).unwrap_or(1))
                    .unwrap_or(0);
                let template = &templates[index.min(templates.len() - 1)];
                if let Some(rumor) = self.publish_rumor(Some(&template.id), now_ms) {
                    let analyst_id = self.choose_rumor_analyst(serial);
                    let ttl_ms = i64::try_from(cfg.rumor_cycle_ttl_ticks.max(1))
                        .unwrap_or(1)
                        .saturating_mul(tick_ms);
                    let cycle = RumorCycleRecord {
                        id: format!("rumor_cycle_{serial:06}"),
                        rumor_id: Some(rumor.id.clone()),
                        analyst_id,
                        template_id: template.id.clone(),
                        topic: rumor.topic.clone(),
                        target_sku: rumor.target_sku.clone(),
                        credibility_bps: rumor.credibility_bps.clamp(0, 10_000),
                        status: "open".to_string(),
                        opened_at_ms: now_ms,
                        resolves_at_ms: now_ms.saturating_add(ttl_ms),
                        resolved_at_ms: None,
                        outcome_bps: 0,
                    };
                    self.realism.rumor_cycles.next_serial = serial.saturating_add(1);
                    self.realism.rumor_cycles.cycles.push(cycle);
                    self.realism.rumor_cycles.last_open_tick = Some(tick);
                    self.realism.rumor_cycles.total_opened =
                        self.realism.rumor_cycles.total_opened.saturating_add(1);
                    self.revision = self.revision.saturating_add(1);
                }
            }
        }
        // Bound cycle history: evict oldest non-open records first.
        let cap = usize::try_from(cfg.max_rumor_cycles)
            .unwrap_or(MAX_RUMOR_CYCLES)
            .min(MAX_RUMOR_CYCLES);
        while self.realism.rumor_cycles.cycles.len() > cap {
            let victim = self
                .realism
                .rumor_cycles
                .cycles
                .iter()
                .position(|cycle| cycle.status != "open")
                .unwrap_or(0);
            self.realism.rumor_cycles.cycles.remove(victim);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_negotiation_record(
        &mut self,
        venue: &str,
        root_id: &str,
        parent_id: Option<&str>,
        round: u32,
        actor_id: &str,
        counterparty_id: &str,
        price_per_unit_cents: Option<i64>,
        quantity: Option<u64>,
        status: &str,
        note: &str,
        now_ms: i64,
    ) -> NegotiationRecord {
        let cfg = self.rules.simulation.realism.clone();
        let serial = self.realism.negotiations.next_serial.max(1);
        let record = NegotiationRecord {
            id: format!("neg_{serial:06}"),
            venue: venue.to_string(),
            root_id: root_id.to_string(),
            parent_id: parent_id.map(str::to_string),
            round,
            actor_id: actor_id.to_string(),
            counterparty_id: counterparty_id.to_string(),
            price_per_unit_cents,
            quantity,
            status: status.to_string(),
            note: truncate_chars(note, MAX_NOTE_CHARS),
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        };
        self.realism.negotiations.next_serial = serial.saturating_add(1);
        self.realism.negotiations.total_rounds =
            self.realism.negotiations.total_rounds.saturating_add(1);
        self.realism.negotiations.records.push(record.clone());
        let cap = usize::try_from(cfg.max_negotiation_records)
            .unwrap_or(MAX_NEGOTIATION_RECORDS)
            .min(MAX_NEGOTIATION_RECORDS);
        if self.realism.negotiations.records.len() > cap {
            let overflow = self.realism.negotiations.records.len() - cap;
            self.realism.negotiations.records.drain(0..overflow);
        }
        record
    }

    fn update_negotiation_status(
        &mut self,
        id: &str,
        status: &str,
        now_ms: i64,
    ) -> Option<NegotiationRecord> {
        let record = self
            .realism
            .negotiations
            .records
            .iter_mut()
            .find(|record| record.id == id)?;
        record.status = status.to_string();
        record.updated_at_ms = now_ms;
        Some(record.clone())
    }

    /// Returns the current counteroffer chain depth for an Exchange offer.
    #[must_use]
    pub fn exchange_negotiation_depth(&self, offer_id: &str) -> u32 {
        let mut depth = 0u32;
        let mut cursor = self
            .exchange
            .offers
            .get(offer_id)
            .and_then(|offer| offer.counter_of.clone());
        let mut hops = 0u8;
        while let Some(id) = cursor {
            if hops >= 16 {
                break;
            }
            hops += 1;
            depth = depth.saturating_add(1);
            cursor = self
                .exchange
                .offers
                .get(&id)
                .and_then(|offer| offer.counter_of.clone());
        }
        depth
    }

    /// Returns the current counteroffer chain depth for a Quiet deal.
    #[must_use]
    pub fn quiet_negotiation_depth(&self, deal_id: &str) -> u32 {
        let mut depth = 0u32;
        let mut cursor = self
            .quiet
            .deals
            .get(deal_id)
            .and_then(|deal| deal.counter_of.clone());
        let mut hops = 0u8;
        while let Some(id) = cursor {
            if hops >= 16 {
                break;
            }
            hops += 1;
            depth = depth.saturating_add(1);
            cursor = self
                .quiet
                .deals
                .get(&id)
                .and_then(|deal| deal.counter_of.clone());
        }
        depth
    }

    /// Enforces the configured negotiation round cap and records an Exchange
    /// counteroffer round. Returns `Err` when the cap is exceeded.
    pub(crate) fn note_exchange_negotiation(
        &mut self,
        old_offer_id: &str,
        new_offer_id: &str,
        actor_id: &str,
        partner_id: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Ok(());
        }
        let max_rounds = u32::from(self.rules.simulation.realism.max_negotiation_rounds.max(1));
        let depth = self.exchange_negotiation_depth(old_offer_id);
        let next_round = depth.saturating_add(1);
        if next_round > max_rounds {
            return Err(WorldError::RealismRuleViolation(
                "negotiation round cap reached".to_string(),
            ));
        }
        let _ = self.record_negotiation_record(
            "exchange",
            old_offer_id,
            Some(old_offer_id),
            next_round,
            actor_id,
            partner_id,
            None,
            None,
            "open",
            "exchange counteroffer",
            now_ms,
        );
        let _ = new_offer_id;
        Ok(())
    }

    /// Enforces the configured negotiation round cap and records a Quiet
    /// counteroffer round.
    pub(crate) fn note_quiet_negotiation(
        &mut self,
        old_deal_id: &str,
        actor_id: &str,
        counterparty_id: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Ok(());
        }
        let max_rounds = u32::from(self.rules.simulation.realism.max_negotiation_rounds.max(1));
        let depth = self.quiet_negotiation_depth(old_deal_id);
        let next_round = depth.saturating_add(1);
        if next_round > max_rounds {
            return Err(WorldError::RealismRuleViolation(
                "negotiation round cap reached".to_string(),
            ));
        }
        let _ = self.record_negotiation_record(
            "quiet",
            old_deal_id,
            Some(old_deal_id),
            next_round,
            actor_id,
            counterparty_id,
            None,
            None,
            "open",
            "quiet counteroffer",
            now_ms,
        );
        Ok(())
    }

    /// Records a Wanted seller counteroffer against an open ad. The poster can
    /// accept/decline via [`Self::respond_wanted_counter`].
    ///
    /// # Errors
    ///
    /// Returns disabled/validation/round-cap/ad errors without mutation.
    pub fn counter_wanted_ad(
        &mut self,
        seller_id: &str,
        ad_id: &str,
        price_per_unit_cents: i64,
        now_ms: i64,
    ) -> Result<NegotiationRecord, WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Err(WorldError::RealismDisabled);
        }
        self.ensure_actor_can_act(seller_id)?;
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.status != crate::wanted::WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        if ad.expires_at_ms <= self.world_time_ms.max(now_ms) {
            return Err(WorldError::WantedAdClosed);
        }
        if ad.poster_id == seller_id || ad.poster_profile_id.as_deref() == Some(seller_id) {
            return Err(WorldError::InvalidWantedAd(
                "cannot counter your own wanted ad".to_string(),
            ));
        }
        if price_per_unit_cents <= 0 || price_per_unit_cents > 1_000_000_000_000 {
            return Err(WorldError::RealismRuleViolation(
                "counter price must be positive and bounded".to_string(),
            ));
        }
        if self.profile(seller_id).is_none()
            && !self.venue_accounts.accounts.contains_key(seller_id)
            && self.firm_id_for_actor_alias(seller_id).is_none()
        {
            return Err(WorldError::ProfileNotFound);
        }
        let max_rounds = u32::from(self.rules.simulation.realism.max_negotiation_rounds.max(1));
        let prior_round = self
            .realism
            .negotiations
            .wanted_rounds
            .get(ad_id)
            .copied()
            .unwrap_or(0);
        let round = prior_round.saturating_add(1);
        if round > max_rounds {
            return Err(WorldError::RealismRuleViolation(
                "negotiation round cap reached".to_string(),
            ));
        }
        let parent_id = self
            .realism
            .negotiations
            .records
            .iter()
            .rev()
            .find(|record| record.venue == "wanted" && record.root_id == ad_id)
            .map(|record| record.id.clone());
        let counterparty = ad.poster_profile_id.as_deref().unwrap_or(&ad.poster_id);
        let record = self.record_negotiation_record(
            "wanted",
            ad_id,
            parent_id.as_deref(),
            round,
            seller_id,
            counterparty,
            Some(price_per_unit_cents),
            Some(ad.remaining),
            "open",
            "wanted price counteroffer",
            now_ms,
        );
        if !self.realism.negotiations.wanted_rounds.contains_key(ad_id) {
            while self.realism.negotiations.wanted_rounds.len() >= MAX_NEGOTIATION_THREADS {
                let Some(victim) = self
                    .realism
                    .negotiations
                    .wanted_rounds
                    .keys()
                    .next()
                    .cloned()
                else {
                    break;
                };
                self.realism.negotiations.wanted_rounds.remove(&victim);
            }
        }
        self.realism
            .negotiations
            .wanted_rounds
            .insert(ad_id.to_string(), round);
        self.revision = self.revision.saturating_add(1);
        Ok(record)
    }

    /// Poster response to a Wanted counteroffer. Accepting adjusts the ad price
    /// and escrow for the remaining quantity and settles one or more matching
    /// units from the seller's real inventory at the negotiated price.
    ///
    /// # Errors
    ///
    /// Returns disabled, ad/negotiation or funds/inventory errors; state is
    /// unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn respond_wanted_counter(
        &mut self,
        poster_id: &str,
        negotiation_id: &str,
        accept: bool,
        now_ms: i64,
    ) -> Result<WantedNegotiationOutcome, WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Err(WorldError::RealismDisabled);
        }
        self.ensure_actor_can_act(poster_id)?;
        let record = self
            .realism
            .negotiations
            .records
            .iter()
            .find(|record| record.id == negotiation_id)
            .cloned()
            .ok_or(WorldError::InvalidWantedAd(
                "negotiation record not found".to_string(),
            ))?;
        if record.venue != "wanted" || record.status != "open" {
            return Err(WorldError::RealismRuleViolation(
                "negotiation is not an open wanted counteroffer".to_string(),
            ));
        }
        let ad = self
            .wanted
            .ads
            .get(&record.root_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        let poster_matches = ad.poster_id == poster_id
            || ad.poster_profile_id.as_deref() == Some(poster_id)
            || record.counterparty_id == poster_id;
        if !poster_matches {
            return Err(WorldError::InvalidWantedAd(
                "only the ad poster can respond to this counteroffer".to_string(),
            ));
        }
        if ad.status != crate::wanted::WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        if !accept {
            let updated = self
                .update_negotiation_status(negotiation_id, "declined", now_ms)
                .unwrap_or(record);
            self.revision = self.revision.saturating_add(1);
            return Ok(WantedNegotiationOutcome {
                negotiation_id: updated.id,
                ad_id: ad.id,
                status: "declined".to_string(),
                paid_cents: 0,
                filled_units: 0,
            });
        }
        let new_price = record
            .price_per_unit_cents
            .filter(|price| *price > 0)
            .ok_or_else(|| {
                WorldError::RealismRuleViolation("counteroffer price missing".to_string())
            })?;
        let seller_id = record.actor_id.clone();
        let mut trial = self.clone();
        let old_escrow = ad.escrow_remaining_cents.max(0);
        let remaining_i64 = i64::try_from(ad.remaining).unwrap_or(i64::MAX);
        let new_escrow = new_price
            .checked_mul(remaining_i64)
            .ok_or_else(|| WorldError::InvalidAmount("wanted escrow overflow".to_string()))?;
        let diff = new_escrow.saturating_sub(old_escrow);
        let poster_is_profile = ad
            .poster_profile_id
            .as_deref()
            .is_some_and(|poster| poster == ad.poster_id);
        if diff > 0 {
            if poster_is_profile {
                trial.lock_profile_vault_escrow(
                    &ad.poster_id,
                    diff,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer top-up",
                    now_ms,
                )?;
            } else {
                trial.debit_venue_wallet(
                    &ad.poster_id,
                    Wallet::Vault,
                    diff,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer top-up",
                    now_ms,
                )?;
            }
        } else if diff < 0 {
            let release = -diff;
            if poster_is_profile {
                trial.release_profile_vault_escrow(
                    &ad.poster_id,
                    release,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer escrow reduction",
                    now_ms,
                );
            } else {
                crate::economy::credit_existing_account(
                    &mut trial,
                    &ad.poster_id,
                    Wallet::Vault,
                    release,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer escrow reduction",
                    now_ms,
                )?;
            }
        }
        if let Some(stored) = trial.wanted.ads.get_mut(&ad.id) {
            stored.price_per_unit_cents = new_price;
            stored.escrow_remaining_cents = new_escrow;
        }
        trial.bump_wanted_cache_epoch();
        let fill = trial.bot_fulfill_wanted_ad(&ad.id, &seller_id, now_ms)?;
        let paid_cents = fill.payout_cents;
        let filled_units = fill.qty;
        if let Some(stored) = trial
            .realism
            .negotiations
            .records
            .iter_mut()
            .find(|item| item.id == negotiation_id)
        {
            stored.status = "settled".to_string();
            stored.updated_at_ms = now_ms;
        }
        trial.revision = trial.revision.saturating_add(1);
        *self = trial;
        Ok(WantedNegotiationOutcome {
            negotiation_id: negotiation_id.to_string(),
            ad_id: ad.id,
            status: "settled".to_string(),
            paid_cents,
            filled_units,
        })
    }

    /// Deterministic shaded/sniping bid plan for one auction/liquidation lot.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn plan_auction_bid(
        &self,
        actor_id: &str,
        lot_id: &str,
        now_ms: i64,
    ) -> Option<AuctionBidPlan> {
        if !self.realism_enabled() || !self.rules.simulation.realism.auction_strategy_enabled {
            return None;
        }
        let lot = self.lots.lots.get(lot_id)?;
        if !lot.is_live() || matches!(lot.kind, crate::lots::LotKind::BundleBuyNow) {
            return None;
        }
        let end_at = lot.end_at_ms;
        if now_ms >= end_at {
            return None;
        }
        if lot.owner_id == actor_id || lot.owner_profile_id.as_deref() == Some(actor_id) {
            return None;
        }
        let profile_ok = self.profile(actor_id).is_some();
        let bot = self.bot_firm_for_actor(actor_id);
        if !profile_ok && bot.is_none() && !self.venue_accounts.accounts.contains_key(actor_id) {
            return None;
        }
        if !self.venue_account_exists(actor_id, Wallet::Vault) {
            return None;
        }
        let archetype = bot.map_or("profile".to_string(), |bot| bot.archetype.clone());
        let min_bid = self.lot_min_next_bid(lot).max(1);
        let fvm: i64 = lot
            .items
            .iter()
            .map(|item| {
                let unit = self.venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref());
                if item.kind == "instance" {
                    unit
                } else {
                    unit.saturating_mul(i64::try_from(item.qty).unwrap_or(i64::MAX))
                }
            })
            .fold(0i64, i64::saturating_add)
            .max(min_bid);
        let max_mult = match archetype.as_str() {
            "sniper" => 10_000,
            "flipper" => 9_200,
            "whale" => 9_800,
            "collector_fund" => 10_500,
            _ => 9_500,
        };
        let mut reservation = mul_div_sat(fvm, max_mult, 10_000).max(min_bid);
        if self.profile(actor_id).is_none() && self.lot_has_promo_guard(lot) {
            reservation = reservation.min(self.bot_lot_max_buy_price(lot, 9_500).max(min_bid));
        }
        let balance = self.venue_balance(actor_id, Wallet::Vault).max(0);
        reservation = reservation.min(balance);
        if reservation < min_bid {
            return None;
        }
        let anti_snipe_ms =
            i64::try_from(self.rules.lot_house.anti_snipe_window_ms).unwrap_or(300_000);
        let remaining_ms = end_at.saturating_sub(now_ms);
        let snipe_window = remaining_ms <= anti_snipe_ms;
        let cfg = self.rules.simulation.realism.clone();
        let shade_cap = i64::try_from(cfg.auction_snipe_shade_bps.min(1_000)).unwrap_or(250);
        let aggressive = matches!(archetype.as_str(), "sniper" | "whale");
        let deterministic_shade = if snipe_window && aggressive {
            0
        } else {
            let raw = signed_bps(
                self.seed,
                "auction_shade",
                &format!("{lot_id}:{actor_id}:{}", now_ms / 1000),
                shade_cap / 2,
            )
            .unsigned_abs();
            i64::try_from(raw.min(shade_cap.unsigned_abs())).unwrap_or(0)
        };
        let shade_cents = mul_div_sat(reservation, deterministic_shade, 10_000);
        let planned = reservation.saturating_sub(shade_cents).max(min_bid);
        let actual_shade = if reservation > 0 {
            mul_div_sat(reservation.saturating_sub(planned), 10_000, reservation)
                .clamp(0, shade_cap)
        } else {
            0
        };
        let strategy = if snipe_window { "snipe" } else { "shade" }.to_string();
        Some(AuctionBidPlan {
            lot_id: lot.id.clone(),
            actor_id: actor_id.to_string(),
            strategy,
            min_bid_cents: min_bid,
            bid_cents: planned,
            shade_bps: actual_shade,
            snipe_window,
        })
    }

    /// Runs one bounded, deterministic auction sniping/bid-shading tick across
    /// active agents with live lots. Returns the number of bids placed.
    #[allow(clippy::too_many_lines)]
    pub fn run_auction_strategy_tick(&mut self, now_ms: i64) -> usize {
        if !self.realism_enabled() || !self.rules.simulation.realism.auction_strategy_enabled {
            return 0;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.realism.auction.last_tick == Some(tick) {
            return 0;
        }
        self.realism.auction.last_tick = Some(tick);
        let cfg = self.rules.simulation.realism.clone();
        let max_events = usize::try_from(cfg.max_auction_events)
            .unwrap_or(MAX_AUCTION_EVENTS)
            .min(MAX_AUCTION_EVENTS);
        if max_events == 0 {
            return 0;
        }
        // `lots.lots` is a BTreeMap keyed by lot id, so iteration is already
        // ordered by id; only the first 8 live non-buy-now lots are needed.
        let live_lots: Vec<(String, i64)> = self
            .lots
            .lots
            .values()
            .filter(|lot| lot.is_live() && !matches!(lot.kind, crate::lots::LotKind::BundleBuyNow))
            .take(8)
            .map(|lot| (lot.id.clone(), lot.end_at_ms))
            .collect();
        if live_lots.is_empty() {
            return 0;
        }
        let is_bidder = |bot: &crate::sim::bots::BotFirm| {
            bot.is_active()
                && matches!(
                    bot.archetype.as_str(),
                    "sniper" | "flipper" | "whale" | "collector_fund"
                )
        };
        let mut bidder_count = 0usize;
        let mut sniper_position = None;
        for bot in self.bots.bots.values().filter(|bot| is_bidder(bot)) {
            if sniper_position.is_none() && bot.archetype == "sniper" {
                sniper_position = Some(bidder_count);
            }
            bidder_count += 1;
        }
        if bidder_count == 0 {
            return 0;
        }
        let mut lot_bidders: Vec<Option<usize>> = Vec::with_capacity(live_lots.len());
        let mut needed_bidders: std::collections::BTreeMap<usize, (String, String)> =
            std::collections::BTreeMap::new();
        for (index, (_, end_at_ms)) in live_lots.iter().enumerate() {
            if now_ms >= *end_at_ms {
                lot_bidders.push(None);
                continue;
            }
            // Prefer snipers close to the end, otherwise rotate archetypes.
            let bidder_index = if *end_at_ms - now_ms <= 600_000 {
                sniper_position.unwrap_or(index % bidder_count)
            } else {
                (index
                    + usize::try_from(tick % u64::try_from(bidder_count).unwrap_or(1)).unwrap_or(0))
                    % bidder_count
            };
            needed_bidders.insert(bidder_index, (String::new(), String::new()));
            lot_bidders.push(Some(bidder_index));
        }
        if let Some(max_needed) = needed_bidders.keys().next_back().copied() {
            for (position, bot) in self
                .bots
                .bots
                .values()
                .filter(|bot| is_bidder(bot))
                .enumerate()
            {
                if position > max_needed {
                    break;
                }
                if let Some(slot) = needed_bidders.get_mut(&position) {
                    slot.0.clone_from(&bot.actor_id);
                    slot.1.clone_from(&bot.archetype);
                }
            }
        }
        let mut placed = 0usize;
        for (index, (lot_id, end_at_ms)) in live_lots.iter().enumerate() {
            if self.realism.auction.events.len() >= max_events && placed >= max_events {
                break;
            }
            let Some(bidder_index) = lot_bidders[index] else {
                continue;
            };
            // Use the current tick time (never a synthetic time near lot end),
            // so sniping decisions, event timestamps and ledger entries are
            // based on actual world time and never future-dated.
            let remaining_now = now_ms;
            let _ = end_at_ms;
            let Some((actor_id, archetype)) = needed_bidders.get(&bidder_index) else {
                continue;
            };
            let Some(plan) = self.plan_auction_bid(actor_id, lot_id, remaining_now) else {
                continue;
            };
            if self
                .place_lot_bid(actor_id, lot_id, plan.bid_cents, remaining_now)
                .is_ok()
            {
                let event_id = self.realism.auction.next_event_id.max(1);
                self.realism.auction.next_event_id = event_id.saturating_add(1);
                let actor_label = public_actor_label(self, actor_id);
                self.realism.auction.events.push(AuctionStrategyEvent {
                    id: event_id,
                    lot_id: lot_id.clone(),
                    actor_label,
                    archetype: archetype.clone(),
                    strategy: plan.strategy.clone(),
                    bid_cents: plan.bid_cents,
                    min_bid_cents: plan.min_bid_cents,
                    shade_bps: plan.shade_bps,
                    snipe_window: plan.snipe_window,
                    at_ms: remaining_now,
                });
                if self.realism.auction.events.len() > max_events {
                    let overflow = self.realism.auction.events.len() - max_events;
                    self.realism.auction.events.drain(0..overflow);
                }
                self.realism.auction.total_bids = self.realism.auction.total_bids.saturating_add(1);
                placed += 1;
                self.revision = self.revision.saturating_add(1);
            }
        }
        placed
    }

    /// Public auction strategy view.
    #[must_use]
    pub fn auction_strategy_view(&self) -> (Vec<AuctionStrategyEvent>, bool) {
        if !self.realism_enabled() || !self.rules.simulation.realism.auction_strategy_enabled {
            return (Vec::new(), false);
        }
        (self.realism.auction.events.clone(), true)
    }

    /// Records prediction market participation and information scoring for one
    /// trade (called from `execute_prediction_trade` only when enabled).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn record_prediction_participation(
        &mut self,
        actor_id: &str,
        market_id: &str,
        volume_cents: i64,
        edge_bps: Option<i64>,
        now_ms: i64,
    ) {
        if !self.realism_enabled() || !self.rules.simulation.realism.prediction_depth_enabled {
            return;
        }
        let Some((firm_id, archetype)) = self
            .bot_firm_for_actor(actor_id)
            .map(|bot| (bot.id.clone(), bot.archetype.clone()))
        else {
            return;
        };
        let _ = firm_id;
        let cfg = self.rules.simulation.realism.clone();
        let cap = usize::try_from(cfg.max_prediction_participation_records)
            .unwrap_or(MAX_PREDICTION_PARTICIPATION_RECORDS)
            .min(MAX_PREDICTION_PARTICIPATION_RECORDS);
        let index = self
            .realism
            .prediction_depth
            .records
            .iter()
            .position(|record| record.market_id == market_id && record.archetype == archetype);
        let index = if let Some(index) = index {
            index
        } else {
            while self.realism.prediction_depth.records.len() >= cap {
                self.realism.prediction_depth.records.remove(0);
            }
            self.realism
                .prediction_depth
                .records
                .push(PredictionParticipationRecord {
                    market_id: market_id.to_string(),
                    archetype: archetype.clone(),
                    ..PredictionParticipationRecord::default()
                });
            self.realism.prediction_depth.records.len() - 1
        };
        let bonus_cap =
            i64::try_from(cfg.prediction_information_bonus_cap_bps.min(10_000)).unwrap_or(500);
        let record = &mut self.realism.prediction_depth.records[index];
        record.trades = record.trades.saturating_add(1);
        record.volume_cents = record.volume_cents.saturating_add(volume_cents.max(0));
        record.last_trade_ms = now_ms;
        let abs_edge = edge_bps.unwrap_or(0).unsigned_abs().min(10_000);
        record.sum_abs_edge_bps = record.sum_abs_edge_bps.saturating_add(abs_edge);
        if record.actor_ids.len() < 32 && !record.actor_ids.iter().any(|id| id == actor_id) {
            record.actor_ids.push(actor_id.to_string());
            record.actor_ids.sort();
        }
        record.unique_actors = u32::try_from(record.actor_ids.len()).unwrap_or(u32::MAX);
        let avg_edge = record
            .sum_abs_edge_bps
            .checked_div(record.trades.max(1))
            .unwrap_or(0);
        let diversity_bonus =
            bonus_cap.saturating_mul(i64::from(record.unique_actors.saturating_sub(1)).min(3));
        record.information_score_bps = i64::try_from(avg_edge)
            .unwrap_or(10_000)
            .saturating_add(diversity_bonus)
            .clamp(0, 10_000);
        self.realism.prediction_depth.total_trades =
            self.realism.prediction_depth.total_trades.saturating_add(1);
        self.realism.prediction_depth.total_volume_cents = self
            .realism
            .prediction_depth
            .total_volume_cents
            .saturating_add(volume_cents.max(0));
    }

    /// Public prediction depth view.
    #[must_use]
    pub fn prediction_depth_view(&self) -> PredictionDepthView {
        if !self.realism_enabled() || !self.rules.simulation.realism.prediction_depth_enabled {
            return PredictionDepthView::default();
        }
        let mut archetypes = BTreeSet::new();
        let records = self
            .realism
            .prediction_depth
            .records
            .iter()
            .map(|record| {
                archetypes.insert(record.archetype.clone());
                PredictionParticipationView {
                    market_id: record.market_id.clone(),
                    archetype: record.archetype.clone(),
                    trades: record.trades,
                    volume_cents: record.volume_cents,
                    unique_actors: record.unique_actors,
                    information_score_bps: record.information_score_bps.clamp(0, 10_000),
                    last_trade_ms: record.last_trade_ms,
                }
            })
            .collect();
        PredictionDepthView {
            enabled: true,
            records,
            tracked_archetypes: archetypes.len(),
            total_trades: self.realism.prediction_depth.total_trades,
            total_volume_cents: self.realism.prediction_depth.total_volume_cents,
        }
    }

    /// Public realism overview for API/profile/league views. Disabled worlds
    /// return empty disabled views without touching state.
    #[must_use]
    pub fn realism_view(&self) -> RealismOverviewView {
        if !self.realism_enabled() {
            return RealismOverviewView::default();
        }
        let (sponsor_contracts, sponsor_stories) = self.sponsorship_view();
        let track_records = self.analyst_track_records_view();
        let negotiation_records: Vec<NegotiationView> = self
            .realism
            .negotiations
            .records
            .iter()
            .map(|record| NegotiationView {
                id: record.id.clone(),
                venue: record.venue.clone(),
                root_id: record.root_id.clone(),
                round: record.round,
                actor_label: self.realism_label(&record.actor_id),
                counterparty_label: self.realism_label(&record.counterparty_id),
                price_per_unit_cents: record.price_per_unit_cents,
                quantity: record.quantity,
                status: record.status.clone(),
                created_at_ms: record.created_at_ms,
                updated_at_ms: record.updated_at_ms,
            })
            .collect();
        let auction_events = self.auction_strategy_view().0;
        RealismOverviewView {
            enabled: true,
            sponsor_contracts,
            sponsor_stories,
            total_sponsor_paid_cents: self.realism.sponsorships.total_paid_cents,
            total_external_sponsor_cents: self.realism.sponsorships.total_external_paid_cents,
            track_records,
            rumor_cycles: self.realism.rumor_cycles.cycles.clone(),
            negotiations: negotiation_records,
            negotiation_rounds: self.realism.negotiations.total_rounds,
            auction_events,
            prediction_depth: self.prediction_depth_view(),
        }
    }

    /// Main deterministic T56 tick hook. Idempotent per tick index; disabled
    /// configs clear stale state deterministically and are otherwise no-ops.
    pub fn on_realism_tick(&mut self, now_ms: i64) {
        if !self.realism_enabled() {
            self.clear_disabled_realism();
            return;
        }
        let cfg = self.rules.simulation.realism.clone();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.realism.last_tick == Some(tick) {
            return;
        }
        if cfg.sponsorships_enabled {
            let _ = self.settle_sponsor_contracts(now_ms);
        }
        if cfg.rumor_cycles_enabled {
            self.run_rumor_cycles_tick(now_ms);
        }
        if cfg.auction_strategy_enabled {
            let _ = self.run_auction_strategy_tick(now_ms);
        }
        // Only persist guards when meaningful state exists (guards themselves
        // are ignored by is_empty so idle-only ticks stay snapshot-omitted).
        if !self.realism.is_empty() {
            self.realism.last_tick = Some(tick);
        }
    }

    /// Hydrates/clamps T56 state on snapshot load. Disabled configs clear
    /// stale state so snapshots stay clean.
    #[allow(clippy::too_many_lines)]
    pub fn hydrate_realism(&mut self) {
        if !self.realism_enabled() {
            self.realism = RealismState::default().into();
            return;
        }
        let cfg = self.rules.simulation.realism.clone();
        let sponsor_cap = usize::try_from(cfg.max_sponsor_contracts)
            .unwrap_or(MAX_SPONSOR_CONTRACTS)
            .min(MAX_SPONSOR_CONTRACTS);
        if self.realism.sponsorships.contracts.len() > sponsor_cap {
            let overflow = self.realism.sponsorships.contracts.len() - sponsor_cap;
            self.realism.sponsorships.contracts.drain(0..overflow);
        }
        let payment_cap = usize::try_from(cfg.max_sponsor_payments)
            .unwrap_or(MAX_SPONSOR_PAYMENTS)
            .min(MAX_SPONSOR_PAYMENTS);
        if self.realism.sponsorships.payments.len() > payment_cap {
            let overflow = self.realism.sponsorships.payments.len() - payment_cap;
            self.realism.sponsorships.payments.drain(0..overflow);
        }
        let story_cap = usize::try_from(cfg.max_sponsor_stories)
            .unwrap_or(MAX_SPONSOR_STORIES)
            .min(MAX_SPONSOR_STORIES);
        if self.realism.sponsorships.stories.len() > story_cap {
            let overflow = self.realism.sponsorships.stories.len() - story_cap;
            self.realism.sponsorships.stories.drain(0..overflow);
        }
        for contract in &mut self.realism.sponsorships.contracts {
            if contract.amount_cents < 0 {
                contract.amount_cents = 0;
            }
            contract.payments_made = contract.payments_made.min(contract.payments_total.max(1));
            contract.total_paid_cents = contract.total_paid_cents.clamp(
                0,
                contract
                    .amount_cents
                    .saturating_mul(i64::from(contract.payments_made)),
            );
            if !matches!(
                contract.status.as_str(),
                "active" | "completed" | "expired" | "defaulted"
            ) {
                contract.status = "completed".to_string();
            }
        }
        let cycle_cap = usize::try_from(cfg.max_rumor_cycles)
            .unwrap_or(MAX_RUMOR_CYCLES)
            .min(MAX_RUMOR_CYCLES);
        if self.realism.rumor_cycles.cycles.len() > cycle_cap {
            let overflow = self.realism.rumor_cycles.cycles.len() - cycle_cap;
            self.realism.rumor_cycles.cycles.drain(0..overflow);
        }
        for cycle in &mut self.realism.rumor_cycles.cycles {
            cycle.credibility_bps = cycle.credibility_bps.clamp(0, 10_000);
            cycle.outcome_bps = cycle.outcome_bps.clamp(-2_000, 2_000);
            if !matches!(
                cycle.status.as_str(),
                "open" | "confirmed" | "denied" | "expired"
            ) {
                cycle.status = "expired".to_string();
            }
        }
        let neg_cap = usize::try_from(cfg.max_negotiation_records)
            .unwrap_or(MAX_NEGOTIATION_RECORDS)
            .min(MAX_NEGOTIATION_RECORDS);
        if self.realism.negotiations.records.len() > neg_cap {
            let overflow = self.realism.negotiations.records.len() - neg_cap;
            self.realism.negotiations.records.drain(0..overflow);
        }
        for record in &mut self.realism.negotiations.records {
            if !matches!(
                record.status.as_str(),
                "open" | "accepted" | "declined" | "settled" | "cancelled" | "expired"
            ) {
                record.status = "expired".to_string();
            }
        }
        let max_rounds = u32::from(cfg.max_negotiation_rounds.max(1));
        for round in self.realism.negotiations.wanted_rounds.values_mut() {
            *round = (*round).clamp(1, max_rounds);
        }
        while self.realism.negotiations.wanted_rounds.len() > MAX_NEGOTIATION_THREADS {
            let Some(victim) = self
                .realism
                .negotiations
                .wanted_rounds
                .keys()
                .next()
                .cloned()
            else {
                break;
            };
            self.realism.negotiations.wanted_rounds.remove(&victim);
        }
        let auction_cap = usize::try_from(cfg.max_auction_events)
            .unwrap_or(MAX_AUCTION_EVENTS)
            .min(MAX_AUCTION_EVENTS);
        if self.realism.auction.events.len() > auction_cap {
            let overflow = self.realism.auction.events.len() - auction_cap;
            self.realism.auction.events.drain(0..overflow);
        }
        let prediction_cap = usize::try_from(cfg.max_prediction_participation_records)
            .unwrap_or(MAX_PREDICTION_PARTICIPATION_RECORDS)
            .min(MAX_PREDICTION_PARTICIPATION_RECORDS);
        if self.realism.prediction_depth.records.len() > prediction_cap {
            let overflow = self.realism.prediction_depth.records.len() - prediction_cap;
            self.realism.prediction_depth.records.drain(0..overflow);
        }
        for record in &mut self.realism.prediction_depth.records {
            record.information_score_bps = record.information_score_bps.clamp(0, 10_000);
            record.actor_ids.truncate(32);
            if record.actor_ids.iter().any(|id| id == "missing") {
                record.actor_ids.retain(|id| id != "missing");
            }
            record.unique_actors = record
                .unique_actors
                .max(u32::try_from(record.actor_ids.len()).unwrap_or(0));
        }
    }
}
