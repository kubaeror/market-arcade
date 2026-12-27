//! Serializable rival, ledger, challenge and profile view types.

use serde::{Deserialize, Serialize};

use super::super::content::ChallengeReward;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PublicTapeStats {
    pub prints: u64,
    pub volume_cents: i64,
    pub buy_cents: i64,
    pub sell_cents: i64,
    pub skus: Vec<String>,
    pub first_print_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalryLedgerEntry {
    pub rival_id: String,
    pub shared_skus: Vec<String>,
    pub profile_volume_cents: i64,
    pub rival_volume_cents: i64,
    pub profile_public_pnl_cents: i64,
    pub rival_public_pnl_cents: i64,
    pub profile_auction_wins: u32,
    pub rival_auction_wins: u32,
    pub profile_wanted_posts: u32,
    pub rival_wanted_posts: u32,
    pub first_shared_move: String,
    pub rivalry_score: i64,
    pub rivalry_label: String,
    pub challenges_played: u32,
    pub challenges_won: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalView {
    pub firm_id: String,
    pub name: String,
    pub spokesperson: String,
    pub archetype: String,
    pub archetype_label: String,
    pub initials: String,
    pub avatar_color: String,
    pub tagline: String,
    pub bio: String,
    pub home_categories: Vec<String>,
    pub risk_profile: String,
    pub capital_tier: u8,
    pub capital_condition: String,
    pub public_volume_cents: i64,
    pub public_prints: u64,
    /// Live net worth in cents when a concrete agent account exists.
    #[serde(default)]
    pub net_worth_cents: i64,
    /// Live realized `PnL` in cents.
    #[serde(default)]
    pub realized_pnl_cents: i64,
    /// Live unrealized `PnL` in cents.
    #[serde(default)]
    pub unrealized_pnl_cents: i64,
    /// Cumulative fees paid in cents.
    #[serde(default)]
    pub fees_cents: i64,
    /// Effective current weekly risk budget in cents.
    #[serde(default)]
    pub weekly_budget_cents: i64,
    /// Lifecycle status (`active`, `former`, `bankrupt`, `retired`).
    #[serde(default)]
    pub status: String,
    /// T32 personality strategy metadata.
    #[serde(default)]
    pub strategy_style: String,
    /// T32 personality risk tolerance metadata in bps.
    #[serde(default)]
    pub risk_tolerance_bps: i64,
    /// T32 personality horizon metadata in ticks.
    #[serde(default)]
    pub horizon_ticks: u32,
    /// Career tier (`1..=5`).
    #[serde(default)]
    pub career_tier: u8,
    /// Bounded reputation scalar.
    #[serde(default)]
    pub reputation: i64,
    /// Bounded trust scalar in bps.
    #[serde(default = "default_rival_trust")]
    pub trust_bps: i64,
    /// Spin-off parent firm id, when any.
    #[serde(default)]
    pub parent_firm_id: Option<String>,
    /// Bounded historical aliases resolving to this firm id.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Narrative faction metadata id when enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction_id: Option<String>,
    /// Narrative faction display name when enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction_name: Option<String>,
    pub assigned_at_ms: i64,
    pub path: String,
    pub ledger: RivalryLedgerEntry,
    pub challenges: Vec<ChallengeProgressView>,
    pub messages: Vec<RivalMessageView>,
}

fn default_rival_trust() -> i64 {
    5_000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalMessageView {
    pub id: u64,
    pub rival_id: String,
    pub subject: String,
    pub body: String,
    pub at_ms: i64,
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChallengeProgressView {
    pub id: String,
    pub rival_id: String,
    pub template_id: String,
    pub name: String,
    pub description: String,
    pub status: String,
    pub objective_kind: String,
    pub target_count: u64,
    pub current_value: i64,
    pub required_value: i64,
    pub rival_progress_value: i64,
    pub sponsor: String,
    pub rewards: Vec<ChallengeReward>,
    pub created_at_ms: i64,
    pub accepted_at_ms: Option<i64>,
    pub ends_at_ms: Option<i64>,
    pub can_accept: bool,
    pub can_claim: bool,
    pub progress_bps: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalsResponse {
    pub profile_id: Option<String>,
    pub path: Option<String>,
    pub tier: Option<u8>,
    pub rivals: Vec<RivalView>,
    pub challenges: Vec<ChallengeProgressView>,
    pub templates: Vec<RivalChallengeTemplateView>,
    pub inbox: Vec<RivalMessageView>,
    /// Bounded NPC-vs-NPC rivalry stats feed (T53 additive field).
    #[serde(default)]
    pub npc_rivalries: Vec<super::super::state::NpcRivalryView>,
    /// Aggregate NPC rivalry counters (T53 additive field).
    #[serde(default)]
    pub npc_rivalry_stats: super::super::state::NpcRivalryStats,
    /// Bounded NPC-vs-NPC challenge feed (T32 additive field).
    #[serde(default)]
    pub npc_challenges: Vec<super::super::state::NpcChallengeView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalChallengeTemplateView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub duration_days: i64,
    pub objective_kind: String,
    pub target_count: u64,
    pub sponsor: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RivalProfileView {
    pub firm: RivalView,
    pub recent_public_prints: Vec<crate::tape::TapeEntry>,
    pub ledger_with_profiles: Vec<RivalryLedgerEntry>,
    /// Bounded NPC-vs-NPC rivalry stats involving this firm (T53 additive).
    #[serde(default)]
    pub npc_rivalries: Vec<super::super::state::NpcRivalryView>,
    /// Bounded NPC-vs-NPC challenges involving this firm (T32 additive).
    #[serde(default)]
    pub npc_challenges: Vec<super::super::state::NpcChallengeView>,
}
