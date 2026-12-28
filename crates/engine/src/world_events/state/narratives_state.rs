// Task T33 narrative/faction/legacy-hall state and public views.
// This file defines the T33 state/view types and is included by `social.rs`
// so `NarrativesState` is exported from the same `world_events::state` module.

/// Maximum bounded factions/syndicates.
pub const MAX_FACTIONS: usize = 8;
/// Maximum active/archived members tracked per faction.
pub const MAX_FACTION_MEMBERS: usize = 64;
/// Maximum bounded inter-faction flow records.
pub const MAX_INTER_FACTION_FLOWS: usize = 64;
/// Maximum bounded legacy hall entries.
pub const MAX_LEGACY_HALL_ENTRIES: usize = 128;
/// Maximum bounded seasonal narrative arcs.
pub const MAX_NARRATIVE_ARCS: usize = 32;
/// Maximum bounded archived member ids retained per faction.
pub const MAX_FACTION_ARCHIVED_MEMBERS: usize = 128;

/// Persisted config-gated narrative metadata (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NarrativesState {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub last_refresh_ms: i64,
    #[serde(default)]
    pub last_refresh_day: Option<u64>,
    #[serde(default)]
    pub factions: Vec<FactionRecord>,
    #[serde(default)]
    pub inter_faction_flows: Vec<InterFactionFlowRecord>,
    #[serde(default)]
    pub arcs: Vec<NarrativeArcRecord>,
    #[serde(default)]
    pub legacy_entries: Vec<LegacyHallEntry>,
}

impl NarrativesState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.initialized
            && self.last_refresh_ms == 0
            && self.last_refresh_day.is_none()
            && self.factions.is_empty()
            && self.inter_faction_flows.is_empty()
            && self.arcs.is_empty()
            && self.legacy_entries.is_empty()
    }
}

/// Faction/syndicate metadata grouping. Metadata only: members keep separate
/// accounts; there is no shared or pooled faction wallet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FactionRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub motto: String,
    #[serde(default)]
    pub alignment_traits: Vec<String>,
    #[serde(default)]
    pub member_ids: Vec<String>,
    #[serde(default)]
    pub archived_member_ids: Vec<String>,
    #[serde(default)]
    pub leader_id: Option<String>,
    #[serde(default)]
    pub created_at_ms: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
}

/// Real cross-faction tape flow aggregate (no new faucet).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InterFactionFlowRecord {
    pub key: String,
    pub faction_a: String,
    pub faction_b: String,
    #[serde(default)]
    pub volume_cents: i64,
    #[serde(default)]
    pub trade_count: u64,
    #[serde(default)]
    pub last_trade_ms: i64,
}

/// Seasonal narrative arc metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NarrativeArcRecord {
    pub id: String,
    pub season_index: u64,
    pub title: String,
    pub theme: String,
    pub rotation: String,
    pub campaign: String,
    #[serde(default)]
    pub leader_faction_id: Option<String>,
    #[serde(default)]
    pub leader_faction_name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub started_at_ms: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
}

/// Archived legacy hall entry preserving former firm public stats/aliases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LegacyHallEntry {
    pub firm_id: String,
    pub slug: String,
    pub name: String,
    pub archetype: String,
    pub status: String,
    #[serde(default)]
    pub career_tier: u8,
    #[serde(default)]
    pub reputation: i64,
    #[serde(default)]
    pub trust_bps: i64,
    #[serde(default)]
    pub public_volume_cents: i64,
    #[serde(default)]
    pub public_prints: u64,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub parent_firm_id: Option<String>,
    #[serde(default)]
    pub archived_at_ms: i64,
    #[serde(default)]
    pub obituary: String,
    #[serde(default)]
    pub faction_id: Option<String>,
    #[serde(default)]
    pub faction_name: Option<String>,
}

/// Public faction view with stats derived from the real public tape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FactionView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub motto: String,
    pub alignment_traits: Vec<String>,
    pub member_ids: Vec<String>,
    pub archived_member_ids: Vec<String>,
    pub member_count: u32,
    pub active_member_count: u32,
    pub archived_member_count: u32,
    pub member_accounts: u32,
    pub leader_id: Option<String>,
    pub public_volume_cents: i64,
    pub public_prints: u64,
    pub trade_count: u64,
    pub influence_bps: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Public inter-faction flow view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InterFactionFlowView {
    pub key: String,
    pub faction_a: String,
    pub faction_b: String,
    pub faction_a_name: String,
    pub faction_b_name: String,
    pub volume_cents: i64,
    pub trade_count: u64,
    pub last_trade_ms: i64,
}

/// Public seasonal arc view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NarrativeArcView {
    pub id: String,
    pub season_index: u64,
    pub title: String,
    pub theme: String,
    pub rotation: String,
    pub campaign: String,
    pub leader_faction_id: Option<String>,
    pub leader_faction_name: String,
    pub summary: String,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Public narratives overview response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NarrativesView {
    pub enabled: bool,
    pub factions: Vec<FactionView>,
    pub inter_faction_flows: Vec<InterFactionFlowView>,
    pub arcs: Vec<NarrativeArcView>,
    pub legacy_entry_count: usize,
}

/// Public legacy hall entry view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LegacyHallEntryView {
    pub firm_id: String,
    pub slug: String,
    pub name: String,
    pub archetype: String,
    pub status: String,
    pub career_tier: u8,
    pub reputation: i64,
    pub trust_bps: i64,
    pub public_volume_cents: i64,
    pub public_prints: u64,
    pub aliases: Vec<String>,
    pub parent_firm_id: Option<String>,
    pub archived_at_ms: i64,
    pub obituary: String,
    pub faction_id: Option<String>,
    pub faction_name: Option<String>,
}

/// Public long-term league season champion row for the legacy hall (T57
/// additive extension of the T33 hall, never a duplicate hall).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SeasonChampionView {
    pub season_index: u64,
    pub season_title: String,
    pub rotation: String,
    pub theme: String,
    pub division_id: String,
    pub participant_id: String,
    pub participant_type: String,
    pub name: String,
    pub points_cents: i64,
}

/// Public legacy hall read model (archived stats, obituaries, arcs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LegacyHallView {
    pub enabled: bool,
    pub entries: Vec<LegacyHallEntryView>,
    pub obituaries: Vec<crate::world_events::state::ObituaryRecord>,
    pub seasonal_arcs: Vec<NarrativeArcView>,
    #[serde(default)]
    pub season_champions: Vec<SeasonChampionView>,
    #[serde(default)]
    pub narrative_event_history: Vec<crate::market_events::MarketEventView>,
    pub generated_at_ms: i64,
}
