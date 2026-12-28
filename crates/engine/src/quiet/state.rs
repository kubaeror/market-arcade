//! Quiet Desk state: deals, private ledger, exposure, limits and leak records.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use super::state_requests::*;

pub use super::books_state::{
    QuietArchetype, QuietCounterparty, QuietIndication, QuietIndicationSide,
};

use crate::venues::StackLine;

/// Quiet deal lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuietDealStatus {
    /// Profile-created offer waiting/auto-evaluated.
    PendingPartner,
    /// Partner countered with an adjusted profile top-up.
    Countered,
    /// Counterparty-initiated offer waiting for the profile.
    PendingProfile,
    /// Settled privately.
    Settled,
    /// Declined with a reason.
    Declined,
    /// Cancelled by the profile before settlement.
    Cancelled,
    /// Expired after 12 game hours.
    Expired,
}

impl QuietDealStatus {
    /// Whether the deal is still open.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(
            self,
            Self::PendingPartner | Self::Countered | Self::PendingProfile
        )
    }
}

/// Escrow held for a pending profile-initiated Quiet deal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QuietDealEscrow {
    /// Unique instance ids marked with `escrow_order_id = quiet:<deal>`.
    #[serde(default)]
    pub instance_ids: Vec<String>,
    /// Detached stack lots held for the deal.
    #[serde(default)]
    pub stack_lots: Vec<crate::venues::BasisStackLot>,
    /// Profile Vault cash locked (`profile_topup + cut`).
    #[serde(default)]
    pub locked_cash_cents: i64,
}

/// One settled Quiet deal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietDealSettlement {
    /// Deal id.
    pub deal_id: String,
    /// Profile-given FVM.
    pub give_fvm_cents: i64,
    /// Received FVM.
    pub receive_fvm_cents: i64,
    /// Profile-given value.
    pub give_value_cents: i64,
    /// Received value.
    pub receive_value_cents: i64,
    /// Cipher cut cents.
    pub cut_cents: i64,
    /// Effective profile top-up.
    pub profile_topup_cents: i64,
    /// Counterparty top-up.
    pub counterparty_topup_cents: i64,
    /// Realized P&L on given items.
    pub realized_pnl_cents: i64,
    /// Excess cash income when top-up exceeded cost.
    pub cash_income_cents: i64,
    /// Allocated received cost basis.
    pub received_cost_basis_cents: i64,
    /// Exposure after settlement.
    pub exposure_after: i64,
    /// Leak id emitted after this settlement, if any.
    #[serde(default)]
    pub leak_id: Option<String>,
    /// Public/anonymous counterparty label (Quiet Desk label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the profile from settlement cash legs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the counterparty from settlement cash
    /// legs (excluding the house cut).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
    /// Settlement game time.
    pub settled_at_ms: i64,
}

/// One concrete instance line summary attached to Quiet deal/history payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QuietInstanceSummary {
    /// Unique instance id.
    pub instance_id: String,
    /// Resolved SKU id.
    #[serde(default)]
    pub sku: String,
    /// Catalog display name (additive, absent only if unknown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Units represented by this line (always 1 for unique instances).
    #[serde(default = "default_summary_qty")]
    pub qty: u64,
}

const fn default_summary_qty() -> u64 {
    1
}

/// One Quiet deal record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietDeal {
    /// Deal id (`qdeal_000001`).
    pub id: String,
    /// Monotonic serial for deterministic RNG salts.
    pub serial: u64,
    /// Profile id.
    pub profile_id: String,
    /// Opaque counterparty id.
    pub counterparty_id: String,
    /// Anonymous label.
    pub label: String,
    /// Archetype key.
    pub archetype: QuietArchetype,
    /// `profile` or `counterparty`.
    pub initiator: String,
    /// Status.
    pub status: QuietDealStatus,
    /// Indication id when the deal came from an indication.
    #[serde(default)]
    pub indication_id: Option<String>,
    /// Profile-given unique instances.
    #[serde(default)]
    pub give_instances: Vec<String>,
    /// Resolved summary rows for `give_instances` (instance id, sku, name).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub give_instance_summaries: Vec<QuietInstanceSummary>,
    /// Profile-given stack lines.
    #[serde(default)]
    pub give_stacks: Vec<StackLine>,
    /// Received unique instances.
    #[serde(default)]
    pub receive_instances: Vec<String>,
    /// Resolved summary rows for `receive_instances` (instance id, sku, name).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receive_instance_summaries: Vec<QuietInstanceSummary>,
    /// Received stack lines.
    #[serde(default)]
    pub receive_stacks: Vec<StackLine>,
    /// Profile-given pct bps.
    pub give_pct_bps: i64,
    /// Received pct bps.
    pub receive_pct_bps: i64,
    /// Profile top-up (original terms).
    pub profile_topup_cents: i64,
    /// Counterparty top-up.
    pub counterparty_topup_cents: i64,
    /// Countered profile top-up requested by the partner.
    #[serde(default)]
    pub counter_profile_topup_cents: Option<i64>,
    /// Give FVM.
    pub give_fvm_cents: i64,
    /// Receive FVM.
    pub receive_fvm_cents: i64,
    /// Give value.
    pub give_value_cents: i64,
    /// Receive value.
    pub receive_value_cents: i64,
    /// Cut bps.
    pub cut_bps: i64,
    /// Cut cents.
    pub cut_cents: i64,
    /// Deal expiry.
    pub expires_at_ms: i64,
    /// Creation game time.
    pub created_at_ms: i64,
    /// Message.
    #[serde(default)]
    pub message: Option<String>,
    /// Original deal id for explicit counteroffers (T56).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter_of: Option<String>,
    /// Decline/counter reason.
    #[serde(default)]
    pub decline_reason: Option<String>,
    /// Escrow for pending profile-initiated deals.
    #[serde(default)]
    pub escrow: Option<QuietDealEscrow>,
    /// Settlement details.
    #[serde(default)]
    pub settlement: Option<QuietDealSettlement>,
}

impl QuietDeal {
    /// Effective profile top-up (`counter` amount when countered).
    #[must_use]
    pub fn effective_profile_topup_cents(&self) -> i64 {
        match self.status {
            QuietDealStatus::Countered => self
                .counter_profile_topup_cents
                .unwrap_or(self.profile_topup_cents),
            _ => self.profile_topup_cents,
        }
    }
}

/// Private Quiet Ledger entry (own-profile visibility only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietLedgerEntry {
    /// Entry id (`qled_000001`).
    pub id: String,
    /// Deal id.
    pub deal_id: String,
    /// Profile id.
    pub profile_id: String,
    /// Counterparty id.
    pub counterparty_id: String,
    /// Anonymous label.
    pub label: String,
    /// Archetype key.
    pub archetype: QuietArchetype,
    /// `profile` or `counterparty`.
    pub initiator: String,
    /// Profile-given items.
    pub give_instances: Vec<String>,
    /// Resolved summary rows for `give_instances` (instance id, sku, name).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub give_instance_summaries: Vec<QuietInstanceSummary>,
    /// Profile-given stacks.
    pub give_stacks: Vec<StackLine>,
    /// Received items.
    pub receive_instances: Vec<String>,
    /// Resolved summary rows for `receive_instances` (instance id, sku, name).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receive_instance_summaries: Vec<QuietInstanceSummary>,
    /// Received stacks.
    pub receive_stacks: Vec<StackLine>,
    /// Give FVM.
    pub give_fvm_cents: i64,
    /// Receive FVM.
    pub receive_fvm_cents: i64,
    /// Give value.
    pub give_value_cents: i64,
    /// Receive value.
    pub receive_value_cents: i64,
    /// Give pct bps.
    #[serde(default = "ten_thousand")]
    pub give_pct_bps: i64,
    /// Receive pct bps.
    #[serde(default = "ten_thousand")]
    pub receive_pct_bps: i64,
    /// Cut bps.
    pub cut_bps: i64,
    /// Cut cents.
    pub cut_cents: i64,
    /// Profile top-up.
    pub profile_topup_cents: i64,
    /// Counterparty top-up.
    pub counterparty_topup_cents: i64,
    /// Realized P&L.
    pub realized_pnl_cents: i64,
    /// Excess cash income.
    pub cash_income_cents: i64,
    /// Received cost basis.
    pub received_cost_basis_cents: i64,
    /// Exposure before.
    pub exposure_before: i64,
    /// Exposure after.
    pub exposure_after: i64,
    /// Whether the trade leaked.
    #[serde(default)]
    pub leaked: bool,
    /// Leak tier when leaked.
    #[serde(default)]
    pub leak_tier: Option<String>,
    /// Game time when the leak was recorded.
    #[serde(default)]
    pub leaked_at_ms: Option<i64>,
    /// Public/anonymous counterparty label (Quiet Desk label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the profile from settlement cash legs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the counterparty from settlement cash
    /// legs (excluding the house cut).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
    /// Settlement game time.
    pub at_ms: i64,
}

/// Leak severity tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuietLeakTier {
    /// Low-severity anonymous rumor.
    Rumor,
    /// Medium-severity whale watch.
    WhaleWatch,
    /// High-severity exposé naming the profile.
    Expose,
}

impl QuietLeakTier {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rumor => "rumor",
            Self::WhaleWatch => "whale_watch",
            Self::Expose => "expose",
        }
    }

    /// Severity in bps.
    #[must_use]
    pub const fn severity_bps(self) -> i64 {
        match self {
            Self::Rumor => 2_500,
            Self::WhaleWatch => 5_500,
            Self::Expose => 8_500,
        }
    }

    /// Rumor credibility in bps.
    #[must_use]
    pub const fn credibility_bps(self) -> i64 {
        match self {
            Self::Rumor => 2_500,
            Self::WhaleWatch => 6_000,
            Self::Expose => 9_000,
        }
    }
}

/// Quiet leak record consumed by Task 9 newsroom and tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietLeak {
    /// Leak id (`qleak_000001`).
    pub id: String,
    /// Deal id that leaked.
    pub deal_id: String,
    /// Tier.
    pub tier: QuietLeakTier,
    /// Plain-text headline for newsroom rumor object.
    pub headline: String,
    /// Plain-text body generated from actual trade data.
    pub body: String,
    /// SKU involved.
    pub sku: String,
    /// Units traded (rounded/approximate in lower tiers, stored actual).
    pub qty: u64,
    /// Value in cents.
    pub value_cents: i64,
    /// Price pct of FVM.
    pub pct_bps: i64,
    /// Profile id only for `Expose`.
    #[serde(default)]
    pub profile_id: Option<String>,
    /// Reference drift bps emitted for delayed correction.
    pub reference_drift_bps: i64,
    /// Leak game time.
    pub at_ms: i64,
}

/// Per-profile exposure and cooling-off state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuietExposureState {
    /// Exposure 0..=max.
    #[serde(default)]
    pub exposure: i64,
    /// Whether cooling-off blocks new deals.
    #[serde(default)]
    pub cooling_off: bool,
    /// Last game day exposure decay ran.
    #[serde(default)]
    pub last_decay_day: u64,
    /// Extra margin penalty bps from leaked trades.
    #[serde(default)]
    pub penalty_bps: i64,
    /// Number of leaks attributed to this profile.
    #[serde(default)]
    pub leak_count: u32,
}

/// Quiet exposure view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietExposureView {
    /// Profile id.
    pub profile_id: String,
    /// Exposure 0..=max.
    pub exposure: i64,
    /// Cooling-off active.
    pub cooling_off: bool,
    /// Config cooling-off threshold.
    pub cooling_off_threshold: i64,
    /// Config resume threshold.
    pub resume_threshold: i64,
    /// Extra penalty bps from leaks.
    pub penalty_bps: i64,
    /// Leaks attributed.
    pub leak_count: u32,
    /// Last leak tier.
    #[serde(default)]
    pub last_leak_tier: Option<String>,
}

/// Filters for private Quiet deal listings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuietHistoryFilter {
    /// Status key or `all`.
    pub status: Option<String>,
}

/// Quiet Desk subsystem state stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuietState {
    /// Whether counterparty books were seeded.
    #[serde(default)]
    pub books_seeded: bool,
    /// Counterparties by id.
    #[serde(default)]
    pub counterparties: BTreeMap<String, QuietCounterparty>,
    /// Indications by id.
    #[serde(default)]
    pub indications: BTreeMap<String, QuietIndication>,
    /// Next indication serial.
    #[serde(default = "one")]
    pub next_indication_serial: u64,
    /// Indication generation round.
    #[serde(default)]
    pub indication_round: u64,
    /// Deals by id.
    #[serde(default)]
    pub deals: BTreeMap<String, QuietDeal>,
    /// Next deal serial.
    #[serde(default = "one")]
    pub next_deal_serial: u64,
    /// Private Quiet Ledger (bounded, own-profile views only).
    #[serde(default)]
    pub ledger: Vec<QuietLedgerEntry>,
    /// Next ledger entry serial.
    #[serde(default = "one")]
    pub next_ledger_serial: u64,
    /// Exposure state per profile.
    #[serde(default)]
    pub exposures: BTreeMap<String, QuietExposureState>,
    /// Daily depth usage keyed `profile|counterparty|sku|day`.
    #[serde(default)]
    pub depth_usage: BTreeMap<String, u64>,
    /// Leak records (for Task 9 newsroom).
    #[serde(default)]
    pub leaks: Vec<QuietLeak>,
    /// Next leak serial.
    #[serde(default = "one")]
    pub next_leak_serial: u64,
    /// Last processed venues tick index.
    #[serde(default)]
    pub last_tick_index: Option<u64>,
}

const fn one() -> u64 {
    1
}

const fn ten_thousand() -> i64 {
    10_000
}
