//! Quiet Desk request and quote-preview types.

use serde::{Deserialize, Serialize};

use crate::venues::StackLine;

/// General Quiet deal request (profile perspective).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietDealRequest {
    /// Counterparty id (required for builder deals).
    #[serde(default)]
    pub counterparty_id: Option<String>,
    /// Unique instances the profile gives.
    #[serde(default)]
    pub give_instances: Vec<String>,
    /// Stack lines the profile gives.
    #[serde(default)]
    pub give_stacks: Vec<StackLine>,
    /// Counterparty unique instance ids the profile receives.
    #[serde(default)]
    pub receive_instances: Vec<String>,
    /// Counterparty stack lines the profile receives.
    #[serde(default)]
    pub receive_stacks: Vec<StackLine>,
    /// Profile-given pct of FVM in bps (default from archetype).
    #[serde(default)]
    pub give_pct_bps: Option<i64>,
    /// Received-items pct of FVM in bps (default from archetype).
    #[serde(default)]
    pub receive_pct_bps: Option<i64>,
    /// Profile Vault top-up to the counterparty.
    #[serde(default)]
    pub profile_topup_cents: i64,
    /// Counterparty Vault top-up to the profile.
    #[serde(default)]
    pub counterparty_topup_cents: i64,
    /// Optional message.
    #[serde(default)]
    pub message: Option<String>,
}

/// Indication execution request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietIndicationRequest {
    /// Indication id.
    #[serde(default)]
    pub indication_id: String,
    /// Units to trade (capped by remaining depth).
    #[serde(default)]
    pub qty: u64,
    /// Profile items given (required for `bid` indications).
    #[serde(default)]
    pub give_instances: Vec<String>,
    /// Profile stack lines given (required for `bid` stack indications).
    #[serde(default)]
    pub give_stacks: Vec<StackLine>,
}

/// Partner evaluation decision for a Quiet deal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuietDecision {
    /// Accepts and settles.
    Accept,
    /// Counters with an adjusted profile top-up.
    Counter,
    /// Declines.
    Decline,
}

/// Quiet quote/preview response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietQuotePreview {
    /// Counterparty id.
    pub counterparty_id: String,
    /// Anonymous label.
    pub label: String,
    /// Archetype key.
    pub archetype: String,
    /// Profile-given items FVM.
    pub give_fvm_cents: i64,
    /// Received items FVM.
    pub receive_fvm_cents: i64,
    /// Profile-given pct bps.
    pub give_pct_bps: i64,
    /// Received pct bps.
    pub receive_pct_bps: i64,
    /// Profile-given agreed value.
    pub give_value_cents: i64,
    /// Received agreed value.
    pub receive_value_cents: i64,
    /// Cipher cut bps.
    pub cut_bps: i64,
    /// Cipher cut cents.
    pub cut_cents: i64,
    /// Profile top-up.
    pub profile_topup_cents: i64,
    /// Counterparty top-up.
    pub counterparty_topup_cents: i64,
    /// Total Vault required from the profile (`topup + cut`).
    pub profile_required_vault_cents: i64,
    /// Profile Vault Balance.
    pub profile_vault_balance_cents: i64,
    /// Counterparty Vault Balance.
    pub counterparty_vault_balance_cents: i64,
    /// Estimated received cost basis pool.
    pub cost_basis_pool_cents: i64,
    /// Partner decision.
    pub decision: QuietDecision,
    /// Counter profile top-up when `decision == counter`.
    #[serde(default)]
    pub counter_profile_topup_cents: Option<i64>,
    /// Exposure before settlement.
    pub exposure_before: i64,
    /// Estimated exposure after settlement.
    pub exposure_after: i64,
    /// Leak chance in bps at estimated exposure.
    pub leak_chance_bps: i64,
    /// Profile is in cooling-off.
    pub cooling_off: bool,
    /// Additional penalty bps from prior leaks.
    pub penalty_bps: i64,
    /// Daily depth limit for this trade's SKUs.
    pub depth_limit_units: u64,
    /// Max single-ticket units per SKU by trust.
    pub ticket_limit_units: u64,
    /// Deal expiry timestamp.
    pub expires_at_ms: i64,
    /// Human-readable reason when declined/countered.
    #[serde(default)]
    pub reason: Option<String>,
}
