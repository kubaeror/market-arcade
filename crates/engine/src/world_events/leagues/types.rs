//! League view and leaderboard serializable types.

use serde::{Deserialize, Serialize};

use super::super::calendar::SeasonNarrativeView;
use super::super::content::DivisionRewardTier;
use super::super::state::{
    GazetteLeagueTable, LeagueRow, LeagueSeasonRecord, LeagueTrophy, LeagueWeekRecord, WeekSnapshot,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DivisionMetaView {
    pub id: String,
    pub name: String,
    pub color: String,
    pub order: u32,
    pub cohort_min: u16,
    pub cohort_max: u16,
    pub reward_table: Vec<DivisionRewardTier>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeagueLiveRow {
    pub participant_id: String,
    pub participant_type: String,
    pub name: String,
    pub status: String,
    pub score_cents: i64,
    pub delta_net_worth_cents: i64,
    pub external_inflows_cents: i64,
    pub liquidation_value_cents: i64,
    pub drawdown_bps: i64,
    pub actions: u32,
    pub rank: u32,
    pub rival: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeagueMembershipView {
    pub profile_id: String,
    pub division_id: String,
    pub division_name: String,
    pub division_color: String,
    pub season_index: u64,
    pub season_week: u64,
    pub joined_week: u64,
    pub joined_at_ms: i64,
    pub current_snapshot: Option<WeekSnapshot>,
    pub current_row: Option<LeagueLiveRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeagueView {
    pub season_weeks: u8,
    pub season_index: u64,
    pub season_week: u64,
    pub weeks_remaining_in_season: u64,
    pub current_week_index: u64,
    pub week_start_ms: i64,
    pub week_ends_at_ms: i64,
    pub season_ends_at_ms: i64,
    pub divisions: Vec<DivisionMetaView>,
    pub membership: Option<LeagueMembershipView>,
    pub current_tables: Vec<GazetteLeagueTable>,
    pub last_settled_week: Option<LeagueWeekRecord>,
    pub seasons: Vec<LeagueSeasonRecord>,
    pub trophies: Vec<LeagueTrophy>,
    /// Current deterministic season metadata/title/campaign (T55).
    pub current_season: SeasonNarrativeView,
    /// Bounded archive of deterministic season narratives (T55).
    pub season_narratives: Vec<SeasonNarrativeView>,
    pub joined: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeaderboardItem {
    pub rank: u32,
    pub participant_id: String,
    pub participant_type: String,
    pub name: String,
    pub initials: String,
    pub avatar_color: String,
    pub archetype: Option<String>,
    pub difficulty: Option<String>,
    pub division_id: Option<String>,
    pub titles: Vec<String>,
    pub net_worth_cents: i64,
    pub change_7d_cents: Option<i64>,
    pub week_score_cents: Option<i64>,
    pub external_inflow_cents: i64,
    /// Live realized `PnL` in cents (immediate, not maintenance-cached).
    #[serde(default)]
    pub realized_pnl_cents: i64,
    /// Live unrealized `PnL` in cents.
    #[serde(default)]
    pub unrealized_pnl_cents: i64,
    /// Cumulative fees paid in cents.
    #[serde(default)]
    pub fees_cents: i64,
    /// Lifecycle status (`active`, `former`, `bankrupt`, `retired`).
    #[serde(default = "default_leaderboard_status")]
    pub status: String,
}

fn default_leaderboard_status() -> String {
    "active".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeaderboardResponse {
    pub items: Vec<LeaderboardItem>,
    pub total: usize,
    pub profiles_count: usize,
    pub bots_count: usize,
}

#[derive(Debug, Clone)]
pub(super) struct BotCohortRow {
    pub(super) row: LeagueRow,
}
