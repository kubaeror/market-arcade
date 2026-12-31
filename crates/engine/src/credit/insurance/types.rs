use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Deterministic actor id of the explicit insurance/guarantee pool account.
pub const INSURANCE_POOL_ACTOR: &str = "credit_insurance_pool";
/// Maximum retained house-credit default loss records.
pub const MAX_HOUSE_DEFAULT_LOSS_RECORDS: usize = 1_024;

const fn serial_one() -> u64 {
    1
}

/// One persisted policy record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsurancePolicy {
    /// Deterministic policy id (`ins_000001`).
    pub id: String,
    /// Actor paying premiums.
    pub policyholder_actor: String,
    /// Actor receiving an approved claim payout.
    pub beneficiary_actor: String,
    /// Reference loan kind (`interbank` or `house`).
    pub reference_kind: String,
    /// Referenced loan id.
    pub reference_id: String,
    /// Maximum claim coverage in cents.
    pub covered_cents: i64,
    /// Latest charged term premium in cents.
    pub premium_cents: i64,
    /// Premium rate used at open in bps.
    #[serde(default)]
    pub premium_rate_bps: i64,
    /// Policy term in days.
    pub term_days: u32,
    /// Open time in game milliseconds.
    pub opened_at_ms: i64,
    /// Expiry time in game milliseconds.
    pub expires_at_ms: i64,
    /// `active`, `expired`, `cancelled` or `claimed`.
    #[serde(default = "default_active_status")]
    pub status: String,
    /// Close/cancel/claim time in game milliseconds.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
    /// Claim time in game milliseconds.
    #[serde(default)]
    pub claimed_at_ms: Option<i64>,
    /// Cumulative claim paid from the pool.
    #[serde(default)]
    pub paid_cents: i64,
    /// Uncovered eligible loss when the pool was insolvent.
    #[serde(default)]
    pub uncovered_cents: i64,
    /// Number of successful renewals.
    #[serde(default)]
    pub renewal_count: u32,
}

fn default_active_status() -> String {
    "active".to_string()
}

/// One defaulted-collateral auction record linked to a liquidation lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultAuction {
    /// Deterministic auction id (`defauction_000001`).
    pub id: String,
    /// Lot House liquidation lot id.
    pub lot_id: String,
    /// Defaulted interbank loan id.
    pub loan_id: String,
    /// Borrowing actor.
    pub borrower_actor: String,
    /// Lending/creditor actor (lot seller/owner).
    pub lender_actor: String,
    /// Unpaid debt at default in cents.
    pub debt_cents: i64,
    /// Guarded market value of collateral escrowed for this auction at
    /// creation in cents (used to avoid double recovery if returned/seized).
    #[serde(default)]
    pub collateral_value_cents: i64,
    /// Value of returned/seized collateral credited against defaulted debt
    /// when the auction closes without a sale (bounded by debt/value).
    #[serde(default)]
    pub returned_collateral_value_cents: i64,
    /// Auction surplus routed to the House Treasury fallback account when the
    /// borrower account was unavailable at settlement.
    #[serde(default)]
    pub surplus_fallback_cents: i64,
    /// `live`, `settled`, `unsold` or `cancelled`.
    #[serde(default = "default_live_status")]
    pub status: String,
    /// Creation time in game milliseconds.
    pub created_at_ms: i64,
    /// Close time in game milliseconds.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
    /// Auction seller proceeds applied to the lender/debt.
    #[serde(default)]
    pub recovered_cents: i64,
    /// Auction proceeds returned to the borrower above the debt.
    #[serde(default)]
    pub borrower_refund_cents: i64,
    /// Guarantee claim automatically paid after settlement.
    #[serde(default)]
    pub guarantee_paid_cents: i64,
}

fn default_live_status() -> String {
    "live".to_string()
}

/// Persisted credit insurance/guarantee state (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsuranceState {
    #[serde(default)]
    pub policies: BTreeMap<String, InsurancePolicy>,
    #[serde(default)]
    pub default_auctions: BTreeMap<String, DefaultAuction>,
    #[serde(default)]
    pub house_default_losses: BTreeMap<String, i64>,
    #[serde(default = "serial_one")]
    pub next_policy_serial: u64,
    #[serde(default = "serial_one")]
    pub next_auction_serial: u64,
    #[serde(default)]
    pub total_premiums_cents: i64,
    #[serde(default)]
    pub total_external_funding_cents: i64,
    #[serde(default)]
    pub total_claims_paid_cents: i64,
    #[serde(default)]
    pub total_claims_uncovered_cents: i64,
    #[serde(default)]
    pub total_default_auctions: u64,
    #[serde(default)]
    pub total_default_auction_recovered_cents: i64,
    #[serde(default)]
    pub total_default_auction_refunded_cents: i64,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
}

impl Default for InsuranceState {
    fn default() -> Self {
        Self {
            policies: BTreeMap::new(),
            default_auctions: BTreeMap::new(),
            house_default_losses: BTreeMap::new(),
            next_policy_serial: 1,
            next_auction_serial: 1,
            total_premiums_cents: 0,
            total_external_funding_cents: 0,
            total_claims_paid_cents: 0,
            total_claims_uncovered_cents: 0,
            total_default_auctions: 0,
            total_default_auction_recovered_cents: 0,
            total_default_auction_refunded_cents: 0,
            last_tick_index: None,
        }
    }
}

impl InsuranceState {
    /// Whether no insurance state has ever been created.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.policies.is_empty()
            && self.default_auctions.is_empty()
            && self.house_default_losses.is_empty()
            && self.next_policy_serial == 1
            && self.next_auction_serial == 1
            && self.total_premiums_cents == 0
            && self.total_external_funding_cents == 0
            && self.total_claims_paid_cents == 0
            && self.total_claims_uncovered_cents == 0
            && self.total_default_auctions == 0
            && self.total_default_auction_recovered_cents == 0
            && self.total_default_auction_refunded_cents == 0
            && self.last_tick_index.is_none()
    }
}

/// Request to open one credit insurance policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsurancePolicyRequest {
    /// `interbank` (default when empty) or `house`.
    #[serde(default)]
    pub reference_kind: String,
    /// Referenced loan id.
    pub reference_id: String,
    /// Coverage amount in cents.
    pub coverage_cents: i64,
    /// Optional override term in days.
    #[serde(default)]
    pub term_days: Option<u32>,
}

/// Result of a successful insurance claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsuranceClaimResult {
    /// Updated policy snapshot.
    pub policy: InsurancePolicy,
    /// Cash paid from the pool to the beneficiary.
    pub paid_cents: i64,
    /// Eligible loss left unpaid because the pool was insolvent.
    pub uncovered_cents: i64,
    /// Pool Vault balance after payout.
    pub pool_balance_after_cents: i64,
}
