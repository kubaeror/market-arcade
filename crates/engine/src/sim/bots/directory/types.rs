use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::super::{AgentStatus, BotFirm, FormerAgent};

/// Bounded public-tape summary for one agent/firm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentPublicStats {
    /// Public prints involving the agent.
    pub prints: u64,
    /// Gross public volume in cents.
    pub volume_cents: i64,
    /// Gross public buy volume in cents.
    pub buy_cents: i64,
    /// Gross public sell volume in cents.
    pub sell_cents: i64,
    /// Latest public print timestamp, when any.
    #[serde(default)]
    pub last_print_ms: Option<i64>,
    /// SKUs traded (bounded to 12 entries).
    #[serde(default)]
    pub skus: Vec<String>,
}

/// One recent public print row with public counterparty label only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentPublicPrintView {
    /// Global Tape print id.
    pub tape_id: u64,
    /// Public print game time.
    pub world_time_ms: i64,
    /// Traded SKU.
    pub sku: String,
    /// Catalog display name.
    pub item_name: String,
    /// Units traded.
    pub qty: u64,
    /// Unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Venue id.
    pub venue: String,
    /// Agent role (`buyer` or `seller`).
    pub role: String,
    /// Public counterparty display label (never a raw id).
    pub counterparty_name: String,
}

/// Public generated-agent profile view for active and archived agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentPublicProfileView {
    /// Firm id.
    pub id: String,
    /// Identity slug.
    pub slug: String,
    /// Public display name.
    pub name: String,
    /// Archetype id.
    pub archetype: String,
    /// Human-readable archetype label.
    pub archetype_label: String,
    /// Initials.
    pub initials: String,
    /// Avatar color.
    pub avatar_color: String,
    /// Tagline.
    pub tagline: String,
    /// Bio.
    pub bio: String,
    /// Bounded strategy traits.
    #[serde(default)]
    pub strategy_traits: Vec<String>,
    /// Home categories.
    #[serde(default)]
    pub home_categories: Vec<String>,
    /// Risk profile.
    pub risk_profile: String,
    /// Capital tier.
    pub capital_tier: u8,
    /// Lifecycle status (`active`, `former`, `bankrupt`, `retired`).
    pub status: String,
    /// Whether the agent is archived/former.
    pub is_former: bool,
    /// Whether this is an analyst firm.
    #[serde(default)]
    pub is_analyst: bool,
    /// Registration timestamp (0 when legacy/unknown).
    #[serde(default)]
    pub joined_at_ms: i64,
    /// Timestamp the agent became former, when archived.
    #[serde(default)]
    pub became_former_at_ms: Option<i64>,
    /// Public tenure in milliseconds (clamped at zero).
    pub tenure_ms: i64,
    /// Public tape summary.
    pub public_stats: AgentPublicStats,
    /// Recent public prints (up to 8, newest first).
    pub recent_prints: Vec<AgentPublicPrintView>,
    /// T32 personality metadata: strategy style.
    #[serde(default)]
    pub strategy_style: String,
    /// T32 personality metadata: risk tolerance in bps.
    #[serde(default)]
    pub risk_tolerance_bps: i64,
    /// T32 personality metadata: planning horizon in ticks.
    #[serde(default)]
    pub horizon_ticks: u32,
    /// Career tier (`1..=5`).
    #[serde(default)]
    pub career_tier: u8,
    /// Lifetime promotions.
    #[serde(default)]
    pub promotions: u32,
    /// Lifetime demotions.
    #[serde(default)]
    pub demotions: u32,
    /// Bounded public reputation scalar (`-1000..=1000`).
    #[serde(default)]
    pub reputation: i64,
    /// Bounded public trust scalar in bps (`0..=10_000`).
    #[serde(default = "super::super::default_trust_bps")]
    pub trust_bps: i64,
    /// Parent firm id for spin-offs, when any.
    #[serde(default)]
    pub parent_firm_id: Option<String>,
    /// Spin-off lineage root id (canonical id for independent firms).
    #[serde(default)]
    pub lineage_root_id: String,
    /// Bounded old names/slugs still resolving to this stable firm id.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Bounded rebrand audit history.
    #[serde(default)]
    pub rebrand_history: Vec<super::super::AgentRebrandRecord>,
    /// Bounded career audit history.
    #[serde(default)]
    pub career_history: Vec<super::super::AgentCareerEvent>,
    /// Bounded NPC-vs-NPC rivalries involving this firm.
    #[serde(default)]
    pub npc_rivalries: Vec<crate::world_events::state::NpcRivalryView>,
    /// Bounded NPC-vs-NPC challenges involving this firm.
    #[serde(default)]
    pub npc_challenges: Vec<crate::world_events::state::NpcChallengeView>,
    /// Narrative faction metadata id when narratives are enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction_id: Option<String>,
    /// Narrative faction display name when narratives are enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction_name: Option<String>,
    /// T56 sponsor/ownership/league-prize contracts involving this firm.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sponsorships: Vec<crate::realism::SponsorContractView>,
    /// T56 public analyst forecast track record (analyst firms with tracked
    /// T44 forecasts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyst_track_record: Option<crate::realism::AnalystTrackRecordView>,
}

/// Public agent directory query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDirectoryQuery {
    /// Case-insensitive search across id/slug/name/archetype/tagline/bio.
    pub query: Option<String>,
    /// Optional archetype filter.
    pub archetype: Option<String>,
    /// Optional status filter (`active`, `former`, `bankrupt`, `retired`,
    /// `all`).
    pub status: Option<String>,
    /// Page size (clamped by callers; 0 behaves as default 20).
    pub limit: usize,
    /// Exclusive id cursor for stable tie-break pagination.
    pub cursor: Option<String>,
}

impl Default for AgentDirectoryQuery {
    fn default() -> Self {
        Self {
            query: None,
            archetype: None,
            status: None,
            limit: 20,
            cursor: None,
        }
    }
}

/// One stable-cursor directory page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentDirectoryPage {
    /// Page items sorted by id ascending.
    pub items: Vec<AgentPublicProfileView>,
    /// Total filtered entries ignoring the cursor.
    pub total: usize,
    /// Effective page limit.
    pub limit: usize,
    /// Cursor for the next page, when more items remain.
    #[serde(default)]
    pub next_cursor: Option<String>,
}

pub(super) const MAX_PUBLIC_SKUS: usize = 12;
pub(super) const MAX_RECENT_PRINTS: usize = 8;

pub(super) struct ResolvedAgent<'a> {
    pub(super) bot: Option<&'a BotFirm>,
    pub(super) former: Option<&'a FormerAgent>,
}

pub(super) struct AgentDirectorySeed {
    pub(super) id: String,
    pub(super) slug: String,
    pub(super) name: String,
    pub(super) archetype: String,
    pub(super) tagline: String,
    pub(super) bio: String,
    pub(super) initials: String,
    pub(super) status: AgentStatus,
}

pub(super) struct RawRecentPrint {
    pub(super) tape_id: u64,
    pub(super) world_time_ms: i64,
    pub(super) sku: String,
    pub(super) qty: u64,
    pub(super) unit_price_cents: i64,
    pub(super) gross_cents: i64,
    pub(super) venue: String,
    pub(super) role: String,
    pub(super) counterparty_actor: String,
}

#[derive(Default)]
pub(super) struct TapeAggregate {
    pub(super) stats: AgentPublicStats,
    pub(super) skus: BTreeSet<String>,
    pub(super) recent: Vec<RawRecentPrint>,
}
