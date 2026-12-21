//! State for rivals, analyst desk and trader leagues.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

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
    pub consensus: BTreeMap<String, ConsensusSnapshot>,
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
