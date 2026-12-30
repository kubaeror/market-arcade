//! Finite-capital bot ecosystem: named firms from `firms.json`, analyst
//! personas, archetype parameters, memory/P&L and deterministic state.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::world::World;

mod accounts;
mod actions;
mod archetypes;
mod directory;
mod identity;
mod init;
mod lifecycle;
pub mod models;
mod realism;
mod scheduler;
mod venues;

pub use accounts::{AgentAccount, AgentStatus, FormerAgent, FrozenAgentMarker, PendingReplenish};
pub use directory::{
    AgentDirectoryPage, AgentDirectoryQuery, AgentPublicPrintView, AgentPublicProfileView,
    AgentPublicStats,
};
pub use identity::{
    GeneratedIdentity, generate_agent_identity, personality_metadata, personality_metadata_for_id,
};
pub(crate) use init::BotFocusPool;
pub use init::{population_targets, try_population_targets};
pub use models::{
    AgentBehaviorProfile, AgentModelInputs, AgentModelMetrics, AgentModelReadView, AgentModelState,
    AgentModelStyle, AgentOrderIntention, AgentOrderSide, AgentPublicSignalBoard,
    AgentReservationQuote, AgentSignalKind, AgentSignalMemory, MAX_AGENT_MODEL_STATE_BYTES,
    MAX_ATTENTION_LIMIT, MAX_HORIZON_TICKS, MAX_INVENTORY_SKEW_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS,
    MAX_LEARNING_RATE_BPS, MAX_PERSISTED_LEARNING_STEPS, MAX_PERSISTED_SIGNAL_ENTRIES,
    MAX_PRIVATE_SIGNAL_BIAS_BPS, MAX_SIGNAL_BOARD_ENTRIES, MAX_SIGNAL_SKU_LEN,
    MAX_STORED_SIGNAL_DELTA_BPS, MIN_HORIZON_TICKS, SIGNAL_BOARD_SCAN_LIMIT,
    agent_model_private_noise_bps, compute_agent_order_intention, compute_agent_reservation_quote,
};
pub use realism::{
    AgentCareerEvent, AgentRebrandRecord, MAX_ALIAS_HISTORY, MAX_CAREER_EVENTS, MAX_CAREER_TIER,
    MAX_NPC_CHALLENGE_SERIAL, MAX_REBRAND_HISTORY, MAX_REPUTATION, MAX_RISK_TOLERANCE_BPS,
    MAX_SPIN_OFF_GENERATION, MAX_TRUST_BPS, MIN_RISK_TOLERANCE_BPS, MIN_TRUST_BPS,
    default_trust_bps, is_default_trust,
};
pub use scheduler::{
    BotActivityCounters, BotActivityMetrics, BotSchedulerCounters, BotSchedulerSlot,
    BotSchedulerState, BotSchedulerTickStats, BotVenue,
};
pub use venues::games::GameDemandAction;

/// One sequential substage of [`World::on_sim_bots_actions`] observed in
/// deterministic execution order for the normal bot tick path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BotStage {
    /// Rebuilds the per-tick order-book cache.
    BookCacheInit,
    /// Refreshes the public agent signal board.
    SignalBoardRefresh,
    /// Ensures the incremental active-agent scheduler index.
    SchedulerIndex,
    /// Scans bot opportunities for this tick.
    Opportunities,
    /// Prunes inactive NPC actors from games.
    NpcPrune,
    /// Runs the bounded scheduler tick (all bot actions for this tick).
    SchedulerTick,
}

impl BotStage {
    /// All substages in canonical execution order.
    pub const ALL: [Self; 6] = [
        Self::BookCacheInit,
        Self::SignalBoardRefresh,
        Self::SchedulerIndex,
        Self::Opportunities,
        Self::NpcPrune,
        Self::SchedulerTick,
    ];

    /// Stable `snake_case` key used by observers and benchmarks.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BookCacheInit => "book_cache_init",
            Self::SignalBoardRefresh => "signal_board",
            Self::SchedulerIndex => "scheduler_index",
            Self::Opportunities => "opportunities",
            Self::NpcPrune => "npc_prune",
            Self::SchedulerTick => "scheduler_tick",
        }
    }
}

/// One inner step of the bounded bot scheduler tick observed with balanced
/// `Start`/`End` events (see [`World::bot_run_scheduler_tick_observed`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SchedulerStep {
    /// Execution of a chosen venue action (`execute_primary_action` /
    /// `execute_secondary_action`).
    ExecuteAction,
    /// Post-action bookkeeping for one scheduler iteration (notes, regime,
    /// rivals, fairness turn marking and counters).
    PostAction,
    /// End-of-tick fairness snapshot, counters and stats commit.
    Finalize,
}

impl SchedulerStep {
    /// All steps in canonical execution order.
    pub const ALL: [Self; 3] = [Self::ExecuteAction, Self::PostAction, Self::Finalize];

    /// Stable `snake_case` key used by observers and benchmarks.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExecuteAction => "execute_action",
            Self::PostAction => "post_action",
            Self::Finalize => "finalize",
        }
    }
}

/// Maximum bot regime/index history points.
pub const MAX_REGIME_HISTORY: usize = 600;
/// Maximum whale alerts retained.
pub const MAX_WHALE_ALERTS: usize = 200;
/// Maximum stored public float estimates.
pub const MAX_FLOAT_ESTIMATES: usize = 120;

/// Reconnaissance/belief memory for one bot firm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotMemory {
    /// Persistent fair-value bias in bps (noisy private estimate anchor).
    #[serde(default)]
    pub bias_bps: i64,
    /// Last game tick the bot acted.
    #[serde(default)]
    pub last_action_tick: Option<u64>,
    /// Cumulative signals observed.
    #[serde(default)]
    pub observations: u64,
    /// Last observed regime.
    #[serde(default)]
    pub last_regime: String,
    /// Consecutive underwater checks (bankruptcy hysteresis).
    #[serde(default)]
    pub distress_ticks: u32,
    /// Pending coupon/capital-war memory value.
    #[serde(default)]
    pub war_intensity: i64,
    /// Game day of the bot's last Collector Circle certification count.
    #[serde(default)]
    pub cert_day: u64,
    /// Collector Circle certifications performed today.
    #[serde(default)]
    pub cert_today: u32,
}

/// Best resting ask reference cached for one tick of bot decisions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct BotBestAsk {
    pub(crate) price_cents: i64,
    pub(crate) seq: u64,
    pub(crate) order_id: String,
    pub(crate) owner_id: String,
}

/// Per-tick cached order-book view built once in `on_sim_bots_actions`.
/// Never persisted; cleared before returning from the tick hook.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct BotBookCache {
    pub(crate) open_buy_skus: BTreeMap<String, BTreeSet<String>>,
    pub(crate) open_sell_skus: BTreeMap<String, BTreeSet<String>>,
    pub(crate) open_buy_counts: BTreeMap<String, usize>,
    pub(crate) open_sell_counts: BTreeMap<String, usize>,
    /// All open limit asks per SKU sorted by `(price, seq, order_id)`.
    pub(crate) asks: BTreeMap<String, Vec<BotBestAsk>>,
    /// SKUs invalidated after a fill/cancel and read by direct sku scan.
    pub(crate) dirty_asks: BTreeSet<String>,
    pub(crate) recent_sell_skus: Vec<String>,
    /// Whether the per-owner/per-SKU maps were populated. Production ticks use
    /// a minimal cache (`recent_sell_skus` only) and read the order book index
    /// directly; full snapshots remain available for focused tests.
    pub(crate) maps_ready: bool,
}

/// One named bot firm with finite capital and strategy parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotFirm {
    pub id: String,
    pub actor_id: String,
    pub name: String,
    pub archetype: String,
    #[serde(default)]
    pub initials: String,
    #[serde(default)]
    pub avatar_color: String,
    /// Compact generated/curated identity slug (omitted when empty for legacy).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub slug: String,
    /// Compact identity tagline (omitted when empty for legacy).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tagline: String,
    /// Compact identity bio (omitted when empty for legacy).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bio: String,
    /// Bounded strategy traits from the T03 vocabulary (omitted when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strategy_traits: Vec<String>,
    #[serde(default)]
    pub home_categories: Vec<String>,
    #[serde(default)]
    pub risk_profile: String,
    #[serde(default)]
    pub capital_tier: u8,
    /// `active`, `former`, `bankrupt`.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub initial_capital_cents: i64,
    #[serde(default)]
    pub realized_pnl_cents: i64,
    #[serde(default)]
    pub fees_cents: i64,
    #[serde(default)]
    pub external_inflow_cents: i64,
    #[serde(default)]
    pub weekly_budget_cents: i64,
    #[serde(default)]
    pub weekly_spent_cents: i64,
    #[serde(default)]
    pub week_index: u64,
    #[serde(default)]
    pub focus_skus: Vec<String>,
    #[serde(default)]
    pub memory: BotMemory,
    #[serde(default)]
    pub reputation: i64,
    #[serde(default)]
    pub obituary_issued: bool,
    #[serde(default)]
    pub became_former_at_ms: Option<i64>,
    #[serde(default)]
    pub is_analyst: bool,
    #[serde(default)]
    pub last_supply_week: u64,
    #[serde(default)]
    pub week_start_net_worth_cents: i64,
    #[serde(default)]
    pub week_start_external_inflow_cents: i64,
    #[serde(default)]
    pub last_net_worth_cents: i64,
    #[serde(default)]
    pub last_unrealized_pnl_cents: i64,
    #[serde(default)]
    pub last_report_week: u64,
    /// Last auto-derived weekly risk budget (used to distinguish explicit
    /// manual overrides from normal live updates).
    #[serde(default)]
    pub computed_weekly_budget_cents: i64,
    /// High-water net worth used for drawdown throttling of risk budgets.
    #[serde(default)]
    pub high_water_net_worth_cents: i64,
    /// Explicit manual-override flag for `weekly_budget_cents` (never inferred
    /// from value comparisons or spend-floor adjustments).
    #[serde(default)]
    pub weekly_budget_overridden: bool,
    /// Registration timestamp used for public tenure displays (0 when legacy).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub joined_at_ms: i64,
    /// Parent firm id for spin-off agents (ownership link; absent otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_firm_id: Option<String>,
    /// T32 personality metadata: strategy style (distinct from T43 behavioral
    /// model weights; omitted while empty for legacy snapshots).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub strategy_style: String,
    /// T32 personality risk tolerance metadata in bps (`0..=10_000`).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub risk_tolerance_bps: i64,
    /// T32 personality planning horizon metadata in game ticks.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub horizon_ticks: u32,
    /// Career tier (`1..=5`) raised/lowered by career events.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub career_tier: u8,
    /// Lifetime promotion count.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub promotions: u32,
    /// Lifetime demotion count.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub demotions: u32,
    /// Bounded trust scalar in bps (`0..=10_000`, neutral `5_000`).
    #[serde(
        default = "default_trust_bps",
        skip_serializing_if = "is_default_trust"
    )]
    pub trust_bps: i64,
    /// Last game day processed by deterministic reputation updates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reputation_day: Option<u64>,
    /// Realized `PnL` already incorporated into reputation outcomes.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub last_reputation_realized_pnl_cents: i64,
    /// Last game day processed by deterministic career review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_career_review_day: Option<u64>,
    /// Root firm id for spin-off lineage (empty for non-spin-offs).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lineage_root_id: String,
    /// Spin-off generation (`0` for founders, bounded for descendants).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub spin_off_generation: u8,
    /// Bounded old brand names retained for alias resolution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_names: Vec<String>,
    /// Bounded old slugs retained for alias resolution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_slugs: Vec<String>,
    /// Bounded rebrand audit history (oldest first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rebrand_history: Vec<AgentRebrandRecord>,
    /// Bounded career audit history (oldest first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub career_history: Vec<AgentCareerEvent>,
    /// Bounded per-agent model state (beliefs, signal queue, learning
    /// counters); omitted while empty for legacy snapshots.
    #[serde(default, skip_serializing_if = "AgentModelState::is_empty")]
    pub model_state: AgentModelState,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_i64(value: &i64) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

impl BotFirm {
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    #[must_use]
    pub fn weekly_budget_remaining(&self) -> i64 {
        self.weekly_budget_cents
            .saturating_sub(self.weekly_spent_cents)
            .max(0)
    }
}

/// Smoothed regime probabilities and current regime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RegimeState {
    #[serde(default)]
    pub current: String,
    #[serde(default)]
    pub probabilities_bps: BTreeMap<String, i64>,
    #[serde(default)]
    pub target_probabilities_bps: BTreeMap<String, i64>,
    #[serde(default)]
    pub conviction_bps: i64,
    #[serde(default)]
    pub metrics: RegimeMetrics,
    #[serde(default)]
    pub last_change_ms: Option<i64>,
    #[serde(default)]
    pub last_update_tick: Option<u64>,
    #[serde(default)]
    pub changes: Vec<RegimeChange>,
}

/// Market inputs to the regime classifier (all integer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RegimeMetrics {
    #[serde(default)]
    pub index_value_micros: i64,
    #[serde(default)]
    pub change_24h_bps: i64,
    #[serde(default)]
    pub change_7d_bps: i64,
    #[serde(default)]
    pub breadth_bps: i64,
    #[serde(default)]
    pub volume_gross_cents: i64,
    #[serde(default)]
    pub avg_spread_bps: i64,
    #[serde(default)]
    pub depth_score_bps: i64,
    #[serde(default)]
    pub volatility_bps: i64,
    #[serde(default)]
    pub sentiment_bullish_bps: i64,
}

/// One bounded regime/index history point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RegimePoint {
    pub at_ms: i64,
    pub index_value_micros: i64,
    pub change_24h_bps: i64,
    pub breadth_bps: i64,
    pub volume_gross_cents: i64,
    pub regime: String,
}

/// Regime transition record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RegimeChange {
    pub at_ms: i64,
    pub from: String,
    pub to: String,
    pub index_value_micros: i64,
    pub change_24h_bps: i64,
    pub conviction_bps: i64,
}

/// Public whale footprint detection alert (derived from public fills only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WhaleAlert {
    pub id: u64,
    pub at_ms: i64,
    pub actor_id: String,
    pub sku: String,
    pub net_buy_units: u64,
    pub notional_cents: i64,
    pub float_share_bps: i64,
    pub note: String,
}

/// Public Supply/Float estimate per SKU (ledger-derived supply counters plus
/// public 24h tape flow).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FloatEstimate {
    pub sku: String,
    /// Live non-house circulating units (`live_units - house_units`).
    pub estimated_float_units: u64,
    pub vault_stock_units: u64,
    /// Cumulative minted units (ledger).
    #[serde(default)]
    pub minted_units: u64,
    /// Cumulative burned units (ledger).
    #[serde(default)]
    pub burned_units: u64,
    /// Live units (`minted - burned`).
    #[serde(default)]
    pub live_units: u64,
    /// Live player-owned units.
    #[serde(default)]
    pub player_units: u64,
    /// Live agent/bot-owned units.
    #[serde(default)]
    pub agent_units: u64,
    /// Live house-owned units.
    #[serde(default)]
    pub house_units: u64,
    /// Live other-venue-owned units.
    #[serde(default)]
    pub venue_units: u64,
    /// Live concrete unique instances.
    #[serde(default)]
    pub unique_units: u64,
    /// Live units held in venue escrow.
    #[serde(default)]
    pub escrowed_units: u64,
    /// Live units with an active time lock.
    #[serde(default)]
    pub locked_units: u64,
    /// Live units pledged as credit collateral.
    #[serde(default)]
    pub collateral_units: u64,
    /// Live non-house circulating units (same as `estimated_float_units`).
    #[serde(default)]
    pub float_units: u64,
    /// Recorded lazy house baseline capacity plan.
    #[serde(default)]
    pub lazy_baseline_units: u64,
    pub recent_buy_units: u64,
    pub recent_sell_units: u64,
    pub volume_24h_cents: i64,
    pub updated_at_ms: i64,
}

/// Hard cap on per-actor daily NPC demand budget entries (bounded LRU map).
pub const GAME_DEMAND_ACTOR_DAY_MAX: usize = 2048;

/// Per-agent per-game-day NPC game-demand budget counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GameDemandActorDay {
    /// Game day index these counters belong to.
    #[serde(default)]
    pub day: u64,
    /// NPC game-demand actions attempted this day.
    #[serde(default)]
    pub actions: u32,
    /// Total economic spend this day in cents (cash spend plus consumed
    /// inventory/credit value), used for daily budget caps.
    #[serde(default)]
    pub spent_cents: i64,
    /// Subset of `spent_cents` from consumed inventory/credit value (non-cash).
    #[serde(default)]
    pub inventory_spent_cents: i64,
}

/// Bounded cumulative NPC game-demand activity metrics for T50/T58.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BotGameDemandMetrics {
    /// Demand-gated actions attempted.
    #[serde(default)]
    pub attempted: u64,
    /// Actions that produced a real engine mutation.
    #[serde(default)]
    pub succeeded: u64,
    /// Attempted actions rejected by the real engine path.
    #[serde(default)]
    pub failed: u64,
    /// Actions declined by demand score/eligibility.
    #[serde(default)]
    pub gated_skips: u64,
    /// Actions declined by per-tick/actor/spend caps.
    #[serde(default)]
    pub cap_skips: u64,
    /// Total tracked wallet spend by NPC game demand in cents.
    #[serde(default)]
    pub spend_cents: i64,
    /// Tracked inventory/credit value consumed by NPC demand actions (trade-up
    /// inputs, sticker craft/scrape basis, Armory credits) in cents.
    #[serde(default)]
    pub inventory_spend_cents: i64,
    /// NPC game case open requests.
    #[serde(default)]
    pub case_open_requests: u64,
    /// NPC game cases opened counting bulk quantity.
    #[serde(default)]
    pub cases_opened: u64,
    /// NPC case spend in cents.
    #[serde(default)]
    pub case_spend_cents: i64,
    /// NPC case outcome intrinsic value in cents.
    #[serde(default)]
    pub case_value_cents: i64,
    /// NPC case battles played.
    #[serde(default)]
    pub battles_played: u64,
    /// NPC battle entry spend in cents.
    #[serde(default)]
    pub battle_entry_spend_cents: i64,
    /// NPC upgrader attempts.
    #[serde(default)]
    pub upgrades_attempted: u64,
    /// NPC upgrader terminal wins.
    #[serde(default)]
    pub upgrades_won: u64,
    /// NPC upgrader stake intrinsic value in cents.
    #[serde(default)]
    pub upgrade_stake_value_cents: i64,
    /// NPC container opening actions succeeded.
    #[serde(default)]
    pub container_opens: u64,
    /// NPC container/key purchase spend in cents.
    #[serde(default)]
    pub container_spend_cents: i64,
    /// NPC trade-up contracts executed.
    #[serde(default)]
    pub trade_ups: u64,
    /// NPC sticker crafts/applies executed.
    #[serde(default)]
    pub sticker_crafts: u64,
    /// NPC sticker scrapes executed.
    #[serde(default)]
    pub sticker_scrapes: u64,
    /// NPC Armory passes bought.
    #[serde(default)]
    pub armory_passes_bought: u64,
    /// NPC Armory offers redeemed.
    #[serde(default)]
    pub armory_redemptions: u64,
    /// NPC Armory pass spend in cents.
    #[serde(default)]
    pub armory_spend_cents: i64,
    /// Real inventory prizes/outcomes minted through NPC demand actions.
    #[serde(default)]
    pub prizes_minted: u64,
}

impl BotGameDemandMetrics {
    /// Whether all counters are zero (omitted from snapshots).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.attempted == 0
            && self.succeeded == 0
            && self.failed == 0
            && self.gated_skips == 0
            && self.cap_skips == 0
            && self.spend_cents == 0
            && self.inventory_spend_cents == 0
            && self.case_open_requests == 0
            && self.cases_opened == 0
            && self.case_spend_cents == 0
            && self.case_value_cents == 0
            && self.battles_played == 0
            && self.battle_entry_spend_cents == 0
            && self.upgrades_attempted == 0
            && self.upgrades_won == 0
            && self.upgrade_stake_value_cents == 0
            && self.container_opens == 0
            && self.container_spend_cents == 0
            && self.trade_ups == 0
            && self.sticker_crafts == 0
            && self.sticker_scrapes == 0
            && self.armory_passes_bought == 0
            && self.armory_redemptions == 0
            && self.armory_spend_cents == 0
            && self.prizes_minted == 0
    }
}

/// Bounded persisted NPC game-demand budgets and metrics.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BotGameDemandState {
    /// Last tick index budget counters apply to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tick: Option<u64>,
    /// Demand actions attempted in `last_tick` (bounded by config cap).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub tick_actions: u32,
    /// Sparse per-actor daily budgets (bounded to active agents).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actor_days: BTreeMap<String, GameDemandActorDay>,
    /// Cumulative bounded metrics for T50/T58.
    #[serde(default, skip_serializing_if = "BotGameDemandMetrics::is_empty")]
    pub metrics: BotGameDemandMetrics,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

impl BotGameDemandState {
    /// Whether no NPC demand budget/metric state has been persisted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.last_tick.is_none()
            && self.tick_actions == 0
            && self.actor_days.is_empty()
            && self.metrics.is_empty()
    }

    /// Returns the mutable daily budget entry for `actor_id`, enforcing the
    /// hard [`GAME_DEMAND_ACTOR_DAY_MAX`] bound even when every tracked actor
    /// is still active: inactive entries are pruned first, then if needed the
    /// deterministic oldest (day, actions, actor id) entry is evicted, and a
    /// new day resets the actor's counters.
    pub fn prepare_actor_day(
        &mut self,
        actor_id: &str,
        active_actor_ids: &BTreeSet<String>,
        day: u64,
    ) -> &mut GameDemandActorDay {
        if !self.actor_days.contains_key(actor_id)
            && self.actor_days.len() >= GAME_DEMAND_ACTOR_DAY_MAX
        {
            if !active_actor_ids.is_empty() {
                self.actor_days
                    .retain(|id, _| active_actor_ids.contains(id));
            }
            while self.actor_days.len() >= GAME_DEMAND_ACTOR_DAY_MAX {
                let victim = self
                    .actor_days
                    .iter()
                    .min_by(|(left_id, left), (right_id, right)| {
                        left.day
                            .cmp(&right.day)
                            .then_with(|| left.actions.cmp(&right.actions))
                            .then_with(|| left_id.cmp(right_id))
                    })
                    .map(|(id, _)| id.clone());
                let Some(victim) = victim else {
                    break;
                };
                self.actor_days.remove(&victim);
            }
        }
        let entry = self.actor_days.entry(actor_id.to_string()).or_default();
        if entry.day != day {
            *entry = GameDemandActorDay {
                day,
                ..GameDemandActorDay::default()
            };
        }
        entry
    }
}

/// Bot ecosystem state persisted in the world snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotsState {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub difficulty: String,
    #[serde(default)]
    pub bots: BTreeMap<String, BotFirm>,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    /// Tick index when the ecosystem was initialized (venue actions start
    /// after a short warm-up).
    #[serde(default)]
    pub initialized_tick: Option<u64>,
    #[serde(default)]
    pub regime: RegimeState,
    #[serde(default)]
    pub index_history: Vec<RegimePoint>,
    #[serde(default)]
    pub whale_alerts: Vec<WhaleAlert>,
    #[serde(default)]
    pub seen_whale_keys: BTreeSet<String>,
    #[serde(default = "one")]
    pub next_whale_id: u64,
    #[serde(default)]
    pub float_estimates: BTreeMap<String, FloatEstimate>,
    #[serde(default)]
    pub next_entrant_serial: u64,
    #[serde(default)]
    pub total_actions: u64,
    #[serde(default)]
    pub total_bankruptcies: u64,
    #[serde(default)]
    pub last_whale_scan_tick: Option<u64>,
    #[serde(default)]
    pub last_maintenance_tick: Option<u64>,
    #[serde(default)]
    pub last_bankruptcy_check_tick: Option<u64>,
    #[serde(default)]
    pub last_regime_news_ms: Option<i64>,
    #[serde(default)]
    pub hot_skus: Vec<String>,
    /// Compact archived former/bankrupt/retired identities (bounded by
    /// `simulation.population.max_archived`; omitted while empty for legacy).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub former_agents: BTreeMap<String, FormerAgent>,
    /// Durable compact frozen markers for archived/pruned retired/bankrupt
    /// identities (bounded deterministically; omitted while empty).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub frozen_agents: BTreeMap<String, FrozenAgentMarker>,
    /// Deterministic serial used by lifecycle births/splits (0 when unused).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub next_agent_serial: u64,
    /// Deferred replenishment slots waiting for `replenish_delay_ticks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_replenishes: Vec<PendingReplenish>,
    /// Last tick index processed by lifecycle birth/replenish checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_lifecycle_birth_tick: Option<u64>,
    /// Last tick index processed by lifecycle retirement checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_lifecycle_retire_tick: Option<u64>,
    /// Bounded fair multi-venue scheduler cursors and cumulative metrics.
    #[serde(default, skip_serializing_if = "BotSchedulerState::is_empty")]
    pub scheduler: BotSchedulerState,
    /// Cumulative agent births since world creation (lifecycle/spin-off).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub lifecycle_births_total: u64,
    /// Cumulative agent deaths/retirements/bankruptcies since world creation.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub lifecycle_deaths_total: u64,
    /// Bounded NPC game-demand budgets/metrics (omitted while empty).
    #[serde(default, skip_serializing_if = "BotGameDemandState::is_empty")]
    pub game_demand: BotGameDemandState,

    /// Transient per-tick bot book cache (never persisted).
    #[serde(skip, default)]
    pub(crate) book_cache: Option<BotBookCache>,
    /// Transient per-tick bounded public signal board (never persisted).
    #[serde(skip, default)]
    pub(crate) signal_board: Option<AgentPublicSignalBoard>,
}

const fn one() -> u64 {
    1
}

impl BotsState {
    /// Active bot count.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.bots.values().filter(|bot| bot.is_active()).count()
    }
}

/// Deterministic risk appetite multiplier in bps for a regime.
#[must_use]
pub const fn regime_risk_multiplier_bps(regime: &str) -> i64 {
    match regime.as_bytes() {
        b"bull" => 11_000,
        b"euphoria" => 12_000,
        b"fear" => 7_500,
        b"crash" => 5_000,
        b"recovery" => 9_000,
        _ => 10_000,
    }
}

/// Deterministic spread multiplier in bps for a regime.
#[must_use]
pub const fn regime_spread_multiplier_bps(regime: &str) -> i64 {
    match regime.as_bytes() {
        b"bull" => 9_000,
        b"euphoria" => 8_000,
        b"fear" => 14_000,
        b"crash" => 20_000,
        b"recovery" => 11_000,
        _ => 10_000,
    }
}

/// Maximum persisted frozen-agent tombstones retained: four per configured
/// archive slot plus fixed founder/reserve headroom. Shared by lifecycle
/// pruning and harness archive-cap invariants so both enforce the same bound.
#[must_use]
pub const fn frozen_agent_cap(max_archived: usize) -> usize {
    max_archived.saturating_mul(4).saturating_add(64)
}

/// Deterministic archetype cadence in ticks between active decisions.
#[must_use]
pub const fn archetype_cadence(archetype: &str) -> u64 {
    match archetype.as_bytes() {
        b"market_maker" => 8,
        b"flipper" => 12,
        b"sniper" => 6,
        b"whale" => 18,
        b"casual_cohort" => 48,
        b"unboxer_alchemist" => 20,
        b"analyst" => 16,
        _ => 24,
    }
}

impl World {
    /// Borrowed current regime label from bot state or fallback classifier.
    #[must_use]
    pub(crate) fn sim_regime_label_ref(&self) -> &str {
        if self.bots.regime.current.is_empty() {
            self.market_regime_label()
        } else {
            self.bots.regime.current.as_str()
        }
    }

    /// Current regime label from bot state or fallback classifier.
    #[must_use]
    pub fn sim_regime_label(&self) -> String {
        self.sim_regime_label_ref().to_string()
    }

    /// Bot actor id helper.
    #[must_use]
    pub fn bot_actor_id(firm_id: &str) -> String {
        accounts::canonical_actor_id(firm_id, false)
    }

    /// Canonical actor id of an active firm, without cloning the full firm.
    pub(crate) fn bot_active_actor_id(&self, firm_id: &str) -> Option<String> {
        self.bots
            .bots
            .get(firm_id)
            .filter(|bot| bot.is_active())
            .map(|bot| bot.actor_id.clone())
    }

    /// Lightweight snapshot of one bot for an action pass. Model state is
    /// borrowed from the live registry by model-aware helpers, so cloning its
    /// bounded signal queue here would only waste allocations per action.
    pub(crate) fn bot_firm_snapshot(&mut self, firm_id: &str) -> Option<BotFirm> {
        let bot = self.bots.bots.get_mut(firm_id)?;
        let model_state = std::mem::take(&mut bot.model_state);
        let snapshot = BotFirm::clone(&*bot);
        bot.model_state = model_state;
        Some(snapshot)
    }
}

/// Local FNV helper for deterministic cadence offsets/salts.
pub(crate) fn fnv1a_local(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}
