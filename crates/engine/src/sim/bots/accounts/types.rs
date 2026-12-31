use serde::{Deserialize, Serialize};

use super::super::BotFirm;

/// Lifecycle status of one autonomous firm account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    /// Active trading firm.
    #[default]
    Active,
    /// Archived former firm (bankrupt or retired); history remains resolvable.
    Former,
    /// Bankrupt former firm.
    Bankrupt,
    /// Explicitly retired firm account.
    Retired,
}

impl AgentStatus {
    /// Maps the persisted `BotFirm.status` string to a typed status.
    #[must_use]
    pub fn from_bot_status(status: &str) -> Self {
        match status.trim() {
            "former" | "inactive" => Self::Former,
            "bankrupt" => Self::Bankrupt,
            "retired" => Self::Retired,
            _ => Self::Active,
        }
    }

    /// Whether this account may trade or act in active venues.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Stable lowercase status label used by public profiles/directory.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Former => "former",
            Self::Bankrupt => "bankrupt",
            Self::Retired => "retired",
        }
    }
}

/// Public identity/account projection for one firm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAccount {
    /// Firm id.
    pub id: String,
    /// Unique canonical actor id (`bot_<firm_id>` / `bot_analyst_<firm_id>`).
    pub actor_id: String,
    /// Lifecycle status.
    pub status: AgentStatus,
}

/// Compact tombstone/archive record for a retired or bankrupt firm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormerAgent {
    /// Firm id.
    pub id: String,
    /// Canonical actor id retained for old tape/ledger/league references.
    pub actor_id: String,
    /// Public display name.
    pub name: String,
    /// Archetype id.
    pub archetype: String,
    /// Identity slug.
    #[serde(default)]
    pub slug: String,
    /// Initials.
    #[serde(default)]
    pub initials: String,
    /// Avatar color.
    #[serde(default)]
    pub avatar_color: String,
    /// Tagline.
    #[serde(default)]
    pub tagline: String,
    /// Bio.
    #[serde(default)]
    pub bio: String,
    /// Bounded strategy traits.
    #[serde(default)]
    pub strategy_traits: Vec<String>,
    /// Bounded home categories.
    #[serde(default)]
    pub home_categories: Vec<String>,
    /// Risk profile.
    #[serde(default)]
    pub risk_profile: String,
    /// Capital tier.
    #[serde(default)]
    pub capital_tier: u8,
    /// Immutable archived status (`former`, `bankrupt`, `retired`).
    pub status: AgentStatus,
    /// Whether this record is an analyst desk firm.
    #[serde(default)]
    pub is_analyst: bool,
    /// Registration timestamp.
    #[serde(default)]
    pub joined_at_ms: i64,
    /// Timestamp the firm became former.
    pub became_former_at_ms: i64,
    /// Timestamp the record entered the bounded archive.
    pub archived_at_ms: i64,
    /// Spin-off parent firm id when applicable.
    #[serde(default)]
    pub parent_firm_id: Option<String>,
    /// Initial capital basis at registration.
    #[serde(default)]
    pub initial_capital_cents: i64,
    /// Cumulative tracked external inflow.
    #[serde(default)]
    pub external_inflow_cents: i64,
    /// Realized `PnL` at archive time.
    #[serde(default)]
    pub realized_pnl_cents: i64,
    /// Cumulative fees paid.
    #[serde(default)]
    pub fees_cents: i64,
    /// Bounded focus SKUs (never unbounded).
    #[serde(default)]
    pub focus_skus: Vec<String>,
    /// Last action tick when known.
    #[serde(default)]
    pub last_action_tick: Option<u64>,
    /// T32 personality strategy style metadata.
    #[serde(default)]
    pub strategy_style: String,
    /// T32 personality risk tolerance metadata in bps.
    #[serde(default)]
    pub risk_tolerance_bps: i64,
    /// T32 personality planning horizon metadata in ticks.
    #[serde(default)]
    pub horizon_ticks: u32,
    /// Career tier at archive time.
    #[serde(default)]
    pub career_tier: u8,
    /// Lifetime promotions at archive time.
    #[serde(default)]
    pub promotions: u32,
    /// Lifetime demotions at archive time.
    #[serde(default)]
    pub demotions: u32,
    /// Reputation at archive time.
    #[serde(default)]
    pub reputation: i64,
    /// Trust scalar at archive time.
    #[serde(default = "super::super::default_trust_bps")]
    pub trust_bps: i64,
    /// Spin-off lineage root id.
    #[serde(default)]
    pub lineage_root_id: String,
    /// Spin-off generation.
    #[serde(default)]
    pub spin_off_generation: u8,
    /// Bounded old brand names retained for alias resolution.
    #[serde(default)]
    pub former_names: Vec<String>,
    /// Bounded old slugs retained for alias resolution.
    #[serde(default)]
    pub former_slugs: Vec<String>,
    /// Bounded rebrand audit history.
    #[serde(default)]
    pub rebrand_history: Vec<super::super::AgentRebrandRecord>,
    /// Bounded career audit history.
    #[serde(default)]
    pub career_history: Vec<super::super::AgentCareerEvent>,
}

/// Durable compact frozen marker retained after an archived public tombstone
/// is pruned, ensuring a retired/bankrupt identity can never become active
/// again (and is never reactivated by static content fallback).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenAgentMarker {
    /// Firm id.
    pub id: String,
    /// Canonical actor id.
    pub actor_id: String,
    /// Public display name retained for labels after tombstone pruning.
    #[serde(default)]
    pub name: String,
    /// Immutable frozen status.
    pub status: AgentStatus,
    /// Whether analyst aliases apply.
    #[serde(default)]
    pub is_analyst: bool,
    /// Archive timestamp used for deterministic bounded pruning.
    #[serde(default)]
    pub archived_at_ms: i64,
}

/// Deferred replenishment slot created when an agent retires/bankrupts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReplenish {
    /// Archetype slot to replenish.
    pub archetype: String,
    /// Tick index at which the slot becomes eligible for replenishment.
    pub due_tick: u64,
    /// Originating former firm id for deterministic ordering.
    pub former_id: String,
}

impl BotFirm {
    /// Typed lifecycle status for this firm.
    #[must_use]
    pub fn agent_status(&self) -> AgentStatus {
        AgentStatus::from_bot_status(&self.status)
    }
}

impl FormerAgent {
    /// Builds the compact archive record from one live bot firm.
    #[must_use]
    pub fn from_bot(bot: &BotFirm, status: AgentStatus, became_former_at_ms: i64) -> Self {
        let mut focus = bot.focus_skus.clone();
        focus.truncate(8);
        Self {
            id: bot.id.clone(),
            actor_id: bot.actor_id.clone(),
            name: bot.name.clone(),
            archetype: bot.archetype.clone(),
            slug: bot.slug.clone(),
            initials: bot.initials.clone(),
            avatar_color: bot.avatar_color.clone(),
            tagline: bot.tagline.clone(),
            bio: bot.bio.clone(),
            strategy_traits: bot.strategy_traits.clone(),
            home_categories: bot.home_categories.clone(),
            risk_profile: bot.risk_profile.clone(),
            capital_tier: bot.capital_tier.max(1),
            status,
            is_analyst: bot.is_analyst || bot.archetype == "analyst",
            joined_at_ms: bot.joined_at_ms,
            became_former_at_ms,
            archived_at_ms: became_former_at_ms,
            parent_firm_id: bot.parent_firm_id.clone(),
            initial_capital_cents: bot.initial_capital_cents,
            external_inflow_cents: bot.external_inflow_cents,
            realized_pnl_cents: bot.realized_pnl_cents,
            fees_cents: bot.fees_cents,
            focus_skus: focus,
            last_action_tick: bot.memory.last_action_tick,
            strategy_style: bot.strategy_style.clone(),
            risk_tolerance_bps: bot.risk_tolerance_bps,
            horizon_ticks: bot.horizon_ticks,
            career_tier: bot.career_tier.max(1),
            promotions: bot.promotions,
            demotions: bot.demotions,
            reputation: bot.reputation,
            trust_bps: bot.trust_bps,
            lineage_root_id: bot.lineage_root_id.clone(),
            spin_off_generation: bot.spin_off_generation,
            former_names: bot.former_names.clone(),
            former_slugs: bot.former_slugs.clone(),
            rebrand_history: bot.rebrand_history.clone(),
            career_history: bot.career_history.clone(),
        }
    }
}
