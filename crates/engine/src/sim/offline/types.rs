//! Serializable Offline Report and baseline types.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::profile::Balances;

/// Baseline captured when a session starts before offline catch-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfflineBaseline {
    pub profile_id: String,
    pub start_world_ms: i64,
    pub end_world_ms: i64,
    pub start_real_ms: i64,
    pub elapsed_real_ms: i64,
    pub balances: Balances,
    pub escrow: Balances,
    pub inventory_fvm_cents: i64,
    pub inventory_cost_basis_cents: i64,
    pub prediction_value_cents: i64,
    pub debt_cents: i64,
    pub net_worth_cents: i64,
    pub external_inflow_cents: i64,
    pub realized_profit_cents: i64,
}

/// One fill involving the profile during catch-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineFill {
    pub tape_id: u64,
    pub at_ms: i64,
    pub sku: String,
    pub qty: u64,
    pub unit_price_cents: i64,
    pub gross_cents: i64,
    pub venue: String,
    pub side: Option<String>,
    pub role: String,
    pub fee_cents: i64,
    pub big_print: bool,
}

/// Aggregated ledger movement by kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfflineLedgerSummary {
    pub count: u64,
    pub net_cents: i64,
}

/// Compact notification row kept in the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineNotification {
    pub id: u64,
    pub at_ms: i64,
    pub world_time_ms: i64,
    pub kind: String,
    pub title: String,
    pub message: String,
}

/// Compact headline row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineHeadline {
    pub id: String,
    pub category: String,
    pub channel: String,
    pub headline: String,
    pub world_time_ms: i64,
    #[serde(default)]
    pub gazette_issue: Option<u64>,
}

/// Regime/index point captured in the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineRegimePoint {
    pub at_ms: i64,
    pub index_value_micros: i64,
    pub change_24h_bps: i64,
    pub regime: String,
}

/// Public quiet leak row (never private ledger details).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineQuietLeak {
    pub id: String,
    pub at_ms: i64,
    pub sku: String,
    pub tier: String,
    pub headline: String,
}

/// Full Offline Report stored as the latest report per profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfflineReport {
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub generated_at_ms: i64,
    #[serde(default)]
    pub elapsed_real_ms: i64,
    #[serde(default)]
    pub elapsed_game_ms: i64,
    #[serde(default)]
    pub ticks: u64,
    #[serde(default)]
    pub start_world_ms: i64,
    #[serde(default)]
    pub end_world_ms: i64,
    #[serde(default)]
    pub balances_before: Balances,
    #[serde(default)]
    pub balances_after: Balances,
    #[serde(default)]
    pub escrow_before: Balances,
    #[serde(default)]
    pub escrow_after: Balances,
    #[serde(default)]
    pub net_worth_before_cents: i64,
    #[serde(default)]
    pub net_worth_after_cents: i64,
    #[serde(default)]
    pub inventory_value_before_cents: i64,
    #[serde(default)]
    pub inventory_value_after_cents: i64,
    #[serde(default)]
    pub inventory_cost_basis_before_cents: i64,
    #[serde(default)]
    pub inventory_cost_basis_after_cents: i64,
    #[serde(default)]
    pub prediction_value_before_cents: i64,
    #[serde(default)]
    pub prediction_value_after_cents: i64,
    #[serde(default)]
    pub debt_before_cents: i64,
    #[serde(default)]
    pub debt_after_cents: i64,
    #[serde(default)]
    pub external_inflow_delta_cents: i64,
    #[serde(default)]
    pub realized_pnl_delta_cents: i64,
    #[serde(default)]
    pub unrealized_pnl_delta_cents: i64,
    #[serde(default)]
    pub fees_paid_cents: i64,
    #[serde(default)]
    pub fills: Vec<OfflineFill>,
    #[serde(default)]
    pub ledger_summary: BTreeMap<String, OfflineLedgerSummary>,
    #[serde(default)]
    pub expired_offers: Vec<String>,
    #[serde(default)]
    pub expired_wanted: Vec<String>,
    #[serde(default)]
    pub ended_lots: Vec<String>,
    #[serde(default)]
    pub watchlist_alerts: Vec<OfflineNotification>,
    #[serde(default)]
    pub promos: Vec<String>,
    #[serde(default)]
    pub index_history: Vec<OfflineRegimePoint>,
    #[serde(default)]
    pub regime_changes: Vec<String>,
    #[serde(default)]
    pub headlines: Vec<OfflineHeadline>,
    #[serde(default)]
    pub gazette_issues: Vec<u64>,
    #[serde(default)]
    pub armory_events: Vec<String>,
    #[serde(default)]
    pub liquidation_events: Vec<String>,
    #[serde(default)]
    pub margin_events: Vec<String>,
    #[serde(default)]
    pub quiet_leaks: Vec<OfflineQuietLeak>,
    #[serde(default)]
    pub locker_events: Vec<String>,
    #[serde(default)]
    pub notifications: Vec<OfflineNotification>,
    /// Daily market recap cards covering the catch-up window.
    #[serde(default)]
    pub daily_recaps: Vec<crate::world_events::DailyRecap>,
    #[serde(default)]
    pub acknowledged: bool,
}
