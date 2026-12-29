//! State for rivals, analyst desk and trader leagues.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::cow::CowSlot;

use super::super::content::{ChallengeObjective, ChallengeReward, FirmsContent};
use super::news::LeagueBotWeekResult;

const fn one() -> u64 {
    1
}

// ---------------------------------------------------------------------------

/// Rivals / analyst / league subsystem state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeaguesState {
    #[serde(default)]
    pub content: FirmsContent,
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    #[serde(default)]
    pub last_day_index: Option<u64>,
    #[serde(default)]
    pub last_week_index: Option<u64>,
    #[serde(default)]
    pub rival_assignments: BTreeMap<String, Vec<RivalAssignment>>,
    #[serde(default)]
    pub rivalry_actions: Vec<RivalryAction>,
    #[serde(default = "one")]
    pub next_rival_action_serial: u64,
    #[serde(default)]
    pub rival_challenges: Vec<RivalChallenge>,
    #[serde(default = "one")]
    pub next_challenge_serial: u64,
    #[serde(default)]
    pub rival_messages: Vec<RivalMessage>,
    #[serde(default = "one")]
    pub next_rival_message_serial: u64,
    #[serde(default)]
    pub rival_capital: BTreeMap<String, RivalCapitalObservation>,
    #[serde(default)]
    pub bankrupt_firms: BTreeSet<String>,
    #[serde(default)]
    pub analyst: AnalystState,
    #[serde(default)]
    pub league: LeagueState,
    /// Bounded NPC-vs-NPC competition/rivalry stats keyed by sorted pair key.
    #[serde(default)]
    pub npc_rivalries: BTreeMap<String, NpcRivalryRecord>,
    /// Bounded per-pair daily guards preserved across rivalry-record churn so
    /// reputation effects/stories fire at most once per pair per day.
    #[serde(default)]
    pub npc_rivalry_daily_guards: BTreeMap<String, NpcRivalryDailyGuard>,
    /// Last processed NPC rivalry refresh tick (idempotency guard).
    #[serde(default)]
    pub last_npc_rivalry_tick: Option<u64>,
    /// Bounded NPC-vs-NPC challenge records driven by active rivalries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub npc_challenges: Vec<NpcChallengeRecord>,
    /// Serial for NPC challenge ids.
    #[serde(default = "one")]
    pub next_npc_challenge_serial: u64,
    /// Config-gated T33 faction/syndicate, flow and legacy hall state
    /// (omitted while empty so disabled configs leave snapshots clean).
    #[serde(default, skip_serializing_if = "NarrativesState::is_empty")]
    pub narratives: NarrativesState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RivalAssignment {
    pub firm_id: String,
    pub path: String,
    pub tier: u8,
    pub assigned_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RivalryAction {
    pub id: u64,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub rival_id: Option<String>,
    /// `trade`, `outbid`, `auction`, `wanted`, `challenge`, `message`, `bankrupt`.
    pub kind: String,
    #[serde(default)]
    pub sku: Option<String>,
    #[serde(default)]
    pub value_cents: i64,
    #[serde(default)]
    pub note: String,
    pub at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RivalChallenge {
    pub id: String,
    pub profile_id: String,
    pub rival_id: String,
    pub template_id: String,
    pub name: String,
    pub description: String,
    pub objective: ChallengeObjective,
    pub sponsor: String,
    pub rewards: Vec<ChallengeReward>,
    /// `offered`, `active`, `declined`, `completed`, `claimed`, `expired`, `lost`.
    pub status: String,
    pub created_at_ms: i64,
    #[serde(default)]
    pub accepted_at_ms: Option<i64>,
    #[serde(default)]
    pub ends_at_ms: Option<i64>,
    #[serde(default)]
    pub completed_at_ms: Option<i64>,
    #[serde(default)]
    pub claimed_at_ms: Option<i64>,
    #[serde(default)]
    pub baseline: ChallengeBaseline,
    #[serde(default)]
    pub rival_target: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChallengeBaseline {
    #[serde(default)]
    pub realized_profit_cents: i64,
    #[serde(default)]
    pub vault_purchase_count: u64,
    #[serde(default)]
    pub quiet_trade_count: u64,
    #[serde(default)]
    pub auction_win_count: u64,
    #[serde(default)]
    pub max_float_share_bps: i64,
    /// Lifetime newsroom/Gazette articles read at baseline.
    #[serde(default)]
    pub read_article_count: u64,
    /// Lifetime Armory Passes activated at baseline.
    #[serde(default)]
    pub armory_pass_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RivalMessage {
    pub id: u64,
    pub profile_id: String,
    pub rival_id: String,
    pub subject: String,
    pub body: String,
    pub at_ms: i64,
    #[serde(default)]
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RivalCapitalObservation {
    pub firm_id: String,
    #[serde(default)]
    pub net_worth_cents: i64,
    #[serde(default)]
    pub cash_cents: i64,
    #[serde(default)]
    pub debt_cents: i64,
    #[serde(default)]
    pub weekly_budget_cents: i64,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AnalystState {
    #[serde(default)]
    pub consensus_day: u64,
    #[serde(default)]
    pub consensus: CowSlot<BTreeMap<String, ConsensusSnapshot>>,
    #[serde(default)]
    pub sentiment: Option<SentimentPoll>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsensusSnapshot {
    pub sku: String,
    pub day: u64,
    pub current_price_cents: i64,
    pub median_target_cents: i64,
    pub low_target_cents: i64,
    pub high_target_cents: i64,
    pub expected_change_bps: i64,
    pub bullish_bps: i64,
    pub bearish_bps: i64,
    pub neutral_bps: i64,
    pub confidence_bps: i64,
    pub analyst_count: usize,
    #[serde(default)]
    pub estimates: Vec<AnalystEstimate>,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalystEstimate {
    pub analyst_id: String,
    pub analyst_name: String,
    pub style: String,
    pub target_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentimentPoll {
    pub day: u64,
    pub bullish_bps: i64,
    pub bearish_bps: i64,
    pub neutral_bps: i64,
    pub sample_size: u32,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeagueState {
    #[serde(default)]
    pub memberships: BTreeMap<String, LeagueMembership>,
    #[serde(default)]
    pub weeks: BTreeMap<u64, LeagueWeekRecord>,
    #[serde(default)]
    pub seasons: Vec<LeagueSeasonRecord>,
    #[serde(default)]
    pub trophies: BTreeMap<String, Vec<LeagueTrophy>>,
    #[serde(default)]
    pub bot_snapshots: BTreeMap<String, LeagueBotSnapshot>,
    #[serde(default)]
    pub bot_week_results: BTreeMap<String, LeagueBotWeekResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeagueMembership {
    pub profile_id: String,
    pub division_id: String,
    pub joined_at_ms: i64,
    pub joined_week: u64,
    #[serde(default)]
    pub season_index: u64,
    #[serde(default)]
    pub current: Option<WeekSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WeekSnapshot {
    pub week_index: u64,
    pub snapshot_at_ms: i64,
    pub net_worth_cents: i64,
    pub external_inflow_cents: i64,
    pub liquidation_value_cents: i64,
    pub peak_net_worth_cents: i64,
    pub low_net_worth_cents: i64,
    pub activity_actions: u64,
    #[serde(default)]
    pub stat_digest: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeagueWeekRecord {
    pub week_index: u64,
    pub season_index: u64,
    pub settled_at_ms: i64,
    #[serde(default)]
    pub divisions: BTreeMap<String, DivisionWeekResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DivisionWeekResult {
    pub division_id: String,
    #[serde(default)]
    pub rows: Vec<LeagueRow>,
    #[serde(default)]
    pub promotions: Vec<String>,
    #[serde(default)]
    pub demotions: Vec<String>,
    #[serde(default)]
    pub top_reward_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeagueRow {
    pub participant_id: String,
    /// `profile` or `bot`.
    pub participant_type: String,
    pub name: String,
    pub division_id: String,
    pub rank: u32,
    pub status: String,
    pub score_cents: i64,
    pub delta_net_worth_cents: i64,
    pub external_inflows_cents: i64,
    pub liquidation_value_cents: i64,
    pub drawdown_bps: i64,
    pub actions: u32,
    pub achieved_at_ms: i64,
    pub start_net_worth_cents: i64,
    pub end_net_worth_cents: i64,
    pub rival: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeagueSeasonRecord {
    pub season_index: u64,
    pub start_week: u64,
    pub end_week: u64,
    pub completed: bool,
    #[serde(default)]
    pub completed_at_ms: Option<i64>,
    #[serde(default)]
    pub champions: BTreeMap<String, SeasonChampion>,
    #[serde(default)]
    pub standings: BTreeMap<String, Vec<SeasonStandingRow>>,
    #[serde(default)]
    pub rewards_granted: bool,
    #[serde(default)]
    pub weeks_counted: Vec<u64>,
    /// Deterministic season narrative title (T55).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Deterministic season rotation name (T55).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rotation: String,
    /// Deterministic season theme (T55).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub theme: String,
    /// Deterministic season campaign label (T55).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub campaign: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SeasonChampion {
    pub division_id: String,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub bot_id: Option<String>,
    pub name: String,
    pub points_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SeasonStandingRow {
    pub participant_id: String,
    pub participant_type: String,
    pub name: String,
    pub division_id: String,
    pub points_cents: i64,
    pub weeks_played: u32,
    pub best_rank: u32,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeagueTrophy {
    pub season_index: u64,
    pub division_id: String,
    pub title: String,
    pub awarded_at_ms: i64,
    /// Deterministic season narrative title when awarded (T55).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub season_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeagueBotSnapshot {
    pub firm_id: String,
    pub net_worth_cents: i64,
    pub external_inflows_cents: i64,
    pub liquidation_value_cents: i64,
    pub drawdown_bps: i64,
    pub updated_at_ms: i64,
}

/// Maximum NPC-vs-NPC rivalry pair records retained per world.
pub const MAX_NPC_RIVALRY_RECORDS: usize = 256;
/// Maximum history snapshots retained per NPC rivalry pair.
pub const MAX_NPC_RIVALRY_HISTORY: usize = 8;
/// Maximum shared SKUs retained per NPC rivalry pair.
pub const MAX_NPC_RIVALRY_SKUS: usize = 12;
/// Maximum per-pair daily guard entries retained across record churn.
pub const MAX_NPC_RIVALRY_DAILY_GUARDS: usize = 4_096;
/// Maximum ranked SKUs inspected for derived quotes per refresh.
pub const MAX_NPC_RIVALRY_QUOTE_SKUS: usize = 24;
/// Maximum ranked SKUs eligible for rivalry pair construction per refresh.
pub const MAX_NPC_RIVALRY_PAIR_SKUS: usize = 64;
/// Maximum firms per SKU considered for pair construction.
pub const MAX_NPC_RIVALRY_FIRMS_PER_SKU: usize = 8;

/// Transient firm → active rivalry record keys lookup used for ordinary
/// rivalry spread tightening, rebuilt when rivalry records refresh. Never
/// serialized.
#[derive(Debug, Clone, Default)]
pub(crate) struct NpcRivalryTighteningIndex {
    pub(crate) built: bool,
    pub(crate) record_count: usize,
    pub(crate) by_firm: std::collections::HashMap<String, Vec<String>>,
}

impl PartialEq for NpcRivalryTighteningIndex {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for NpcRivalryTighteningIndex {}

/// Compact per-pair daily effect/story guard persisted outside volatile records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NpcRivalryDailyGuard {
    #[serde(default)]
    pub last_effect_day: Option<u64>,
    #[serde(default)]
    pub last_story_day: Option<u64>,
    #[serde(default)]
    pub last_challenge_day: Option<u64>,
    #[serde(default)]
    pub last_seen_ms: i64,
}

/// One bounded historical snapshot of NPC rivalry intensity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NpcRivalrySnapshot {
    pub at_ms: i64,
    #[serde(default)]
    pub competition_score: i64,
    #[serde(default)]
    pub intensity_bps: i64,
    #[serde(default)]
    pub price_war_bps: i64,
    #[serde(default)]
    pub a_liquidity_share_bps: i64,
    #[serde(default)]
    pub b_liquidity_share_bps: i64,
}

/// Persisted NPC-vs-NPC competition stats driven by real public quote/fill flow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NpcRivalryRecord {
    /// Canonical sorted key `"{firm_a}|{firm_b}"`.
    pub key: String,
    pub firm_a: String,
    pub firm_b: String,
    #[serde(default)]
    pub firm_a_name: String,
    #[serde(default)]
    pub firm_b_name: String,
    #[serde(default)]
    pub shared_fill_skus: Vec<String>,
    #[serde(default)]
    pub shared_quote_skus: Vec<String>,
    /// Highest-overlap/activity shared SKU for stories and gazette rows.
    #[serde(default)]
    pub top_sku: Option<String>,
    #[serde(default)]
    pub a_fills: u64,
    #[serde(default)]
    pub b_fills: u64,
    #[serde(default)]
    pub a_volume_cents: i64,
    #[serde(default)]
    pub b_volume_cents: i64,
    #[serde(default)]
    pub a_liquidity_share_bps: i64,
    #[serde(default)]
    pub b_liquidity_share_bps: i64,
    #[serde(default)]
    pub price_war_bps: i64,
    #[serde(default)]
    pub competition_score: i64,
    #[serde(default)]
    pub intensity_bps: i64,
    /// `active` or `archived` (at least one firm retired/bankrupt).
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub first_seen_ms: i64,
    #[serde(default)]
    pub last_updated_ms: i64,
    #[serde(default)]
    pub last_updated_tick: u64,
    /// Last day a reputational effect was applied for this pair.
    #[serde(default)]
    pub last_effect_day: Option<u64>,
    /// Last day a newsroom story was published for this pair (anti-spam).
    #[serde(default)]
    pub last_story_day: Option<u64>,
    /// Bounded most-recent history snapshots (oldest first).
    #[serde(default)]
    pub history: Vec<NpcRivalrySnapshot>,
}

/// Public projection of one NPC rivalry pair with display names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NpcRivalryView {
    pub key: String,
    pub firm_a: String,
    pub firm_b: String,
    pub firm_a_name: String,
    pub firm_b_name: String,
    pub shared_skus: Vec<String>,
    pub shared_sku_names: Vec<String>,
    #[serde(default)]
    pub top_sku: Option<String>,
    #[serde(default)]
    pub top_sku_name: String,
    pub a_fills: u64,
    pub b_fills: u64,
    pub a_volume_cents: i64,
    pub b_volume_cents: i64,
    pub a_liquidity_share_bps: i64,
    pub b_liquidity_share_bps: i64,
    pub price_war_bps: i64,
    pub competition_score: i64,
    pub intensity_bps: i64,
    pub status: String,
    pub first_seen_ms: i64,
    pub last_updated_ms: i64,
    pub history_points: usize,
}

/// Aggregate NPC rivalry feed counters for API/read models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NpcRivalryStats {
    pub total_pairs: usize,
    pub active_pairs: usize,
    pub archived_pairs: usize,
    pub max_intensity_bps: i64,
    pub tracked_shared_skus: usize,
}

/// Maximum bounded NPC-vs-NPC challenges retained.
pub const MAX_NPC_CHALLENGES: usize = 128;
/// Maximum active NPC challenges per firm.
pub const MAX_NPC_CHALLENGES_PER_FIRM: usize = 2;

/// Persisted NPC-vs-NPC challenge driven by real rivalry stats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NpcChallengeRecord {
    pub id: String,
    pub key: String,
    pub firm_a: String,
    pub firm_b: String,
    pub challenger: String,
    pub challenged: String,
    #[serde(default)]
    pub kind: String,
    /// `active`, `resolved` or `archived`.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub target_bps: i64,
    #[serde(default)]
    pub challenger_value_bps: i64,
    #[serde(default)]
    pub challenged_value_bps: i64,
    #[serde(default)]
    pub created_at_ms: i64,
    #[serde(default)]
    pub resolved_at_ms: Option<i64>,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub resolution: String,
}

/// Public projection of one NPC-vs-NPC challenge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NpcChallengeView {
    pub id: String,
    pub key: String,
    pub firm_a: String,
    pub firm_b: String,
    pub firm_a_name: String,
    pub firm_b_name: String,
    pub challenger: String,
    pub challenged: String,
    pub challenger_name: String,
    pub challenged_name: String,
    pub kind: String,
    pub status: String,
    pub target_bps: i64,
    pub challenger_value_bps: i64,
    pub challenged_value_bps: i64,
    pub created_at_ms: i64,
    pub resolved_at_ms: Option<i64>,
    pub updated_at_ms: i64,
    pub resolution: String,
}

// T33 narrative state types (defined in narratives.rs, re-exported here via social).
include!("narratives_state.rs");
