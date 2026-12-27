//! Newsroom, wires, Gazette, triggers, obituaries and firm report types.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One generated newsroom/Gazette/wire article.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsArticle {
    pub id: String,
    /// Tab category (`market`, `updates`, `rumours`, `whale_watch`, `vault`,
    /// `quiet_desk`, `armory`, `event`).
    pub category: String,
    /// Content news channel key (`newsroom_headlines`, `gazette`, wire keys).
    pub channel: String,
    #[serde(default)]
    pub section: Option<String>,
    pub headline: String,
    pub lead: String,
    pub body: String,
    pub author: String,
    #[serde(default)]
    pub author_initials: String,
    #[serde(default)]
    pub author_color: String,
    pub world_time_ms: i64,
    #[serde(default)]
    pub related_skus: Vec<String>,
    #[serde(default)]
    pub event_id: Option<String>,
    #[serde(default)]
    pub rumor_id: Option<String>,
    #[serde(default)]
    pub credibility: Option<String>,
    #[serde(default)]
    pub credibility_bps: Option<i64>,
    #[serde(default)]
    pub featured_items: Vec<String>,
    #[serde(default)]
    pub wire_id: Option<String>,
    #[serde(default)]
    pub gazette_issue: Option<u64>,
    #[serde(default)]
    pub is_rumor: bool,
    /// Regime-driven editorial tone label (calm/bull/euphoria/fear/crash/recovery).
    #[serde(default)]
    pub tone: String,
}

/// One entry in a live wire feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEntry {
    pub id: u64,
    pub channel: String,
    pub headline: String,
    pub body: String,
    pub author: String,
    pub world_time_ms: i64,
    #[serde(default)]
    pub related_skus: Vec<String>,
    #[serde(default)]
    pub event_id: Option<String>,
    #[serde(default)]
    pub trigger: String,
    #[serde(default)]
    pub featured_items: Vec<String>,
}

/// Captured bounded wire event queued by engine hooks or MIB ingestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PendingWireEvent {
    pub trigger: String,
    pub channel: String,
    #[serde(default)]
    pub context: BTreeMap<String, String>,
    #[serde(default)]
    pub related_skus: Vec<String>,
}

/// Bounded per-event cursors used to synthesize wires/news without re-reading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewsCursors {
    #[serde(default)]
    pub last_tape_id: u64,
    #[serde(default)]
    pub last_leak_serial: u64,
    #[serde(default)]
    pub last_armory_passes: u64,
    #[serde(default)]
    pub last_armory_redemptions: u64,
    #[serde(default)]
    pub last_armory_credits_spent: u64,
    #[serde(default)]
    pub last_quote_tick: u64,
    #[serde(default)]
    pub last_armory_rotation: u32,
    #[serde(default)]
    pub processed_lot_ids: Vec<String>,
}

/// Hook record for Task 11 bots triggered by events (bankruptcy waves, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotTrigger {
    pub id: u64,
    pub kind: String,
    pub created_at_ms: i64,
    #[serde(default)]
    pub event_id: Option<String>,
    #[serde(default)]
    pub payload: Value,
}

/// One archived Gazette issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GazetteIssue {
    pub issue_number: u64,
    pub reported_week_index: u64,
    pub week_start_ms: i64,
    pub week_end_ms: i64,
    pub published_at_ms: i64,
    pub title: String,
    pub cover_headline: String,
    pub cover_lead: String,
    pub cover_body: String,
    #[serde(default)]
    pub cover_sku: Option<String>,
    #[serde(default)]
    pub top_headlines: Vec<NewsArticle>,
    #[serde(default)]
    pub index_summary: IndexSummary,
    #[serde(default)]
    pub top_prints: Vec<GazettePrintRow>,
    #[serde(default)]
    pub top_flips: Vec<GazetteFlipRow>,
    #[serde(default)]
    pub league_tables: Vec<GazetteLeagueTable>,
    #[serde(default)]
    pub obituaries: Vec<ObituaryRecord>,
    #[serde(default)]
    pub armory_review: GazetteArmoryReview,
    #[serde(default)]
    pub rumor_verdicts: Vec<GazetteRumorVerdict>,
    #[serde(default)]
    pub analyst_desk: GazetteAnalystDesk,
    #[serde(default)]
    pub rival_watch: Vec<GazetteRivalRow>,
    #[serde(default)]
    pub npc_rivalries: Vec<GazetteNpcRivalRow>,
    #[serde(default)]
    pub firm_reports: Vec<GazetteFirmReport>,
    #[serde(default)]
    pub quiet_leaks: Vec<GazetteLeakRow>,
    #[serde(default)]
    pub upcoming: Vec<KnownEventView>,
    #[serde(default)]
    pub articles: Vec<NewsArticle>,
    #[serde(default)]
    pub featured_items: Vec<String>,
    #[serde(default)]
    pub sections: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct IndexSummary {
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
    pub regime: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazettePrintRow {
    pub tape_id: u64,
    pub sku: String,
    pub item_name: String,
    pub qty: u64,
    pub unit_price_cents: i64,
    pub gross_cents: i64,
    pub venue: String,
    pub buyer: String,
    pub seller: String,
    pub world_time_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteFlipRow {
    pub handle: String,
    pub sku: String,
    pub item_name: String,
    pub qty: u64,
    pub buy_price_cents: i64,
    pub sell_price_cents: i64,
    pub profit_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteLeagueTable {
    pub division_id: String,
    pub division_name: String,
    #[serde(default)]
    pub rows: Vec<GazetteLeagueRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteLeagueRow {
    pub rank: u32,
    pub participant_id: String,
    pub participant_type: String,
    pub name: String,
    pub status: String,
    pub score_cents: i64,
    pub delta_net_worth_cents: i64,
    pub status_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ObituaryRecord {
    pub id: u64,
    pub firm_id: String,
    pub firm_name: String,
    pub archetype: String,
    pub closed_at_ms: i64,
    #[serde(default)]
    pub lots_pending: u64,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteArmoryReview {
    pub rotation_index: u32,
    pub theme: String,
    pub passes_bought_total: u64,
    pub redemptions_total: u64,
    pub credits_spent_total: u64,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteRumorVerdict {
    pub rumor_id: String,
    pub topic: String,
    pub headline: String,
    pub credibility: String,
    pub verdict: String,
    #[serde(default)]
    pub resolved_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteAnalystDesk {
    #[serde(default)]
    pub sample_size: usize,
    #[serde(default)]
    pub median_change_bps: i64,
    #[serde(default)]
    pub bullish_symbols: Vec<String>,
    #[serde(default)]
    pub bearish_symbols: Vec<String>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteRivalRow {
    pub profile_id: String,
    pub rival_id: String,
    pub rival_name: String,
    pub rivalry_label: String,
    pub shared_skus: usize,
    pub challenges_played: u32,
    pub challenges_won: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteNpcRivalRow {
    pub firm_a: String,
    pub firm_b: String,
    pub firm_a_name: String,
    pub firm_b_name: String,
    pub shared_skus: usize,
    pub top_sku_name: String,
    pub competition_score: i64,
    pub intensity_bps: i64,
    pub price_war_bps: i64,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteFirmReport {
    pub firm_id: String,
    pub firm_name: String,
    pub title: String,
    pub body: String,
    pub net_worth_change_cents: i64,
    pub realized_pnl_cents: i64,
    pub unrealized_pnl_cents: i64,
    pub top_positions: Vec<String>,
    pub outlook: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteLeakRow {
    pub tier: String,
    pub headline: String,
    pub sku: String,
    pub qty: u64,
    pub value_cents: i64,
    pub credibility_bps: i64,
    pub at_ms: i64,
}

/// Known upcoming calendar entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KnownEventView {
    pub template_id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub starts_at_ms: i64,
    pub ends_at_ms: i64,
    pub active: bool,
    pub period_days: i64,
    pub offset_days: i64,
    #[serde(default)]
    pub related_skus: Vec<String>,
}

/// Input accepted from Task 11 for a weekly firm report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FirmReportInput {
    pub firm_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub net_worth_change_cents: i64,
    #[serde(default)]
    pub realized_pnl_cents: i64,
    #[serde(default)]
    pub unrealized_pnl_cents: i64,
    #[serde(default)]
    pub top_positions: Vec<String>,
    #[serde(default)]
    pub largest_trades: Vec<String>,
    #[serde(default)]
    pub strategy: String,
    #[serde(default)]
    pub outlook: String,
}

/// Stored report record with week metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FirmReportRecord {
    pub id: u64,
    pub firm_id: String,
    pub firm_name: String,
    pub week_index: u64,
    pub title: String,
    pub body: String,
    pub net_worth_change_cents: i64,
    pub realized_pnl_cents: i64,
    pub unrealized_pnl_cents: i64,
    pub top_positions: Vec<String>,
    pub largest_trades: Vec<String>,
    pub strategy: String,
    pub outlook: String,
    pub submitted_at_ms: i64,
}

/// Task 11 hook: explicit weekly bot result provided for league settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LeagueBotWeekResult {
    pub firm_id: String,
    pub week_index: u64,
    pub start_net_worth_cents: i64,
    pub end_net_worth_cents: i64,
    pub external_inflows_cents: i64,
    pub liquidation_value_cents: i64,
    pub drawdown_bps: i64,
    pub score_cents: i64,
}
