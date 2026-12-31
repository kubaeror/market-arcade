use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::venues::StackLine;

/// Maximum retained interbank offers (oldest inactive/terminal pruned).
pub const MAX_INTERBANK_OFFERS: usize = 512;
/// Maximum retained interbank loan records (oldest closed pruned).
pub const MAX_INTERBANK_LOANS: usize = 1_024;

/// One active lending/deposit offer in the interbank market.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankOffer {
    /// Deterministic offer id (`ib_offer_000001`).
    pub id: String,
    /// Lender actor id (profile or venue/agent account).
    pub lender_actor: String,
    /// Original offered principal in cents.
    pub original_amount_cents: i64,
    /// Remaining undrawn principal in cents.
    pub remaining_cents: i64,
    /// Base daily rate in bps before borrower risk pricing.
    pub daily_rate_bps: i64,
    /// Maximum tenor in days.
    pub tenor_days: u32,
    /// Maximum origination LTV in bps.
    pub max_ltv_bps: i64,
    /// Creation time in game milliseconds.
    pub created_at_ms: i64,
    /// Whether new draws are still allowed.
    pub active: bool,
}

/// One interbank loan record (active or terminal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankLoan {
    /// Deterministic loan id (`ib_loan_000001`).
    pub id: String,
    /// Source offer id when drawn from an offer.
    #[serde(default)]
    pub offer_id: Option<String>,
    /// Lender actor id.
    pub lender_actor: String,
    /// Borrower actor id.
    pub borrower_actor: String,
    /// Outstanding principal in cents.
    pub principal_cents: i64,
    /// Unpaid accrued interest in cents.
    #[serde(default)]
    pub accrued_interest_cents: i64,
    /// Risk-adjusted daily simple rate in bps.
    pub daily_rate_bps: i64,
    /// Open time in game milliseconds.
    pub opened_at_ms: i64,
    /// Last accrual timestamp in game milliseconds.
    pub last_accrual_ms: i64,
    /// Due timestamp in game milliseconds.
    pub due_at_ms: i64,
    /// Interest remainder carry in numerator micro-units.
    #[serde(default)]
    pub accrual_remainder: i64,
    /// Cumulative accrued interest.
    #[serde(default)]
    pub total_interest_accrued_cents: i64,
    /// Cumulative paid interest (transferred to lender/house).
    #[serde(default)]
    pub total_interest_paid_cents: i64,
    /// Cumulative principal repaid.
    #[serde(default)]
    pub total_principal_repaid_cents: i64,
    /// Pledged instance collateral ids.
    #[serde(default)]
    pub collateral_instances: Vec<String>,
    /// Pledged stack collateral ids.
    #[serde(default)]
    pub collateral_stacks: Vec<String>,
    /// `active`, `repaid` or `defaulted`.
    #[serde(default = "default_loan_status")]
    pub status: String,
    /// Close timestamp when terminal.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
    /// Written-off shortfall on default.
    #[serde(default)]
    pub written_off_cents: i64,
}

fn default_loan_status() -> String {
    "active".to_string()
}

impl InterbankLoan {
    /// Whether the loan is still active.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    /// Total outstanding debt (principal + unpaid interest) in cents.
    #[must_use]
    pub fn debt_cents(&self) -> i64 {
        self.principal_cents
            .saturating_add(self.accrued_interest_cents)
    }
}

/// Persisted interbank market state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InterbankState {
    #[serde(default)]
    pub offers: BTreeMap<String, InterbankOffer>,
    #[serde(default)]
    pub loans: BTreeMap<String, InterbankLoan>,
    #[serde(default = "one")]
    pub next_offer_serial: u64,
    #[serde(default = "one")]
    pub next_loan_serial: u64,
    #[serde(default)]
    pub total_principal_lent_cents: i64,
    #[serde(default)]
    pub total_interest_paid_cents: i64,
    #[serde(default)]
    pub total_house_fees_cents: i64,
    #[serde(default)]
    pub total_repayments_cents: i64,
    #[serde(default)]
    pub total_defaults: u64,
    #[serde(default)]
    pub total_liquidations: u64,
    #[serde(default)]
    pub total_bad_debt_cents: i64,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
}

const fn one() -> u64 {
    1
}

impl InterbankState {
    /// Whether no interbank market state has ever been created.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.offers.is_empty()
            && self.loans.is_empty()
            && self.total_principal_lent_cents == 0
            && self.total_interest_paid_cents == 0
            && self.total_house_fees_cents == 0
            && self.total_repayments_cents == 0
            && self.total_defaults == 0
            && self.total_liquidations == 0
            && self.total_bad_debt_cents == 0
            && self.last_tick_index.is_none()
    }
}

/// Request to open a lending/deposit offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankOfferRequest {
    pub amount_cents: i64,
    #[serde(default)]
    pub daily_rate_bps: u64,
    #[serde(default)]
    pub tenor_days: u32,
    #[serde(default)]
    pub max_ltv_bps: Option<u64>,
}

/// Request to draw a loan from an offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankDrawRequest {
    pub offer_id: String,
    pub principal_cents: i64,
    #[serde(default)]
    pub instance_ids: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<StackLine>,
}

/// Request to repay an interbank loan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankRepayRequest {
    pub loan_id: String,
    #[serde(default)]
    pub amount_cents: Option<i64>,
}
