//! Serializable credit state: accounts, loans, collateral and history.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::views::CreditSummaryView;

/// Maximum credit history entries retained per actor.
pub const MAX_CREDIT_HISTORY: usize = 80;

/// One active loan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditLoan {
    pub id: String,
    pub principal_cents: i64,
    pub accrued_interest_cents: i64,
    pub opened_at_ms: i64,
    pub last_accrual_ms: i64,
    pub daily_rate_bps: i64,
    pub origination_fee_cents: i64,
    #[serde(default)]
    pub margin_called_at_ms: Option<i64>,
    #[serde(default)]
    pub margin_deadline_ms: Option<i64>,
    #[serde(default)]
    pub accrual_remainder: i64,
    #[serde(default)]
    pub total_interest_accrued_cents: i64,
}

impl CreditLoan {
    #[must_use]
    pub fn debt_cents(&self) -> i64 {
        self.principal_cents
            .saturating_add(self.accrued_interest_cents)
    }
}

/// One credit history row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditHistoryEntry {
    pub id: u64,
    pub at_ms: i64,
    /// `borrow`, `repay`, `collateral_add`, `collateral_remove`, `margin_call`,
    /// `margin_cure`, `liquidation`.
    pub kind: String,
    pub amount_cents: i64,
    pub ltv_bps: i64,
    #[serde(default)]
    pub loan_id: Option<String>,
    #[serde(default)]
    pub note: String,
}

/// Per-actor credit account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CreditAccount {
    #[serde(default)]
    pub loan: Option<CreditLoan>,
    #[serde(default)]
    pub collateral_instances: Vec<String>,
    #[serde(default)]
    pub collateral_stacks: Vec<String>,
    #[serde(default)]
    pub history: Vec<CreditHistoryEntry>,
    #[serde(default = "one")]
    pub next_history_id: u64,
    #[serde(default)]
    pub total_interest_paid_cents: i64,
    #[serde(default)]
    pub total_principal_repaid_cents: i64,
    #[serde(default)]
    pub total_fees_paid_cents: i64,
    #[serde(default)]
    pub liquidation_count: u64,
}

const fn one() -> u64 {
    1
}

/// All credit accounts and house credit book state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CreditState {
    #[serde(default)]
    pub accounts: BTreeMap<String, CreditAccount>,
    #[serde(default)]
    pub house_credit_budget_cents: i64,
    #[serde(default)]
    pub house_credit_outstanding_cents: i64,
    #[serde(default)]
    pub total_fees_cents: i64,
    #[serde(default)]
    pub total_interest_collected_cents: i64,
    #[serde(default)]
    pub total_bad_debt_cents: i64,
    #[serde(default)]
    pub total_liquidations: u64,
    #[serde(default = "one")]
    pub next_loan_serial: u64,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    /// Agent-to-agent interbank market state (T13; omitted while empty).
    #[serde(default, skip_serializing_if = "super::InterbankState::is_empty")]
    pub interbank: super::InterbankState,
    /// Credit insurance/guarantee pool state (T15; omitted while empty).
    #[serde(default, skip_serializing_if = "super::InsuranceState::is_empty")]
    pub insurance: super::InsuranceState,
}

/// Request for borrow preview/execute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CreditBorrowRequest {
    pub principal_cents: i64,
    #[serde(default)]
    pub instance_ids: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<crate::venues::StackLine>,
}

/// Request for repay preview/execute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CreditRepayRequest {
    /// Amount to pay; `None` or `0`-less means full payoff.
    #[serde(default)]
    pub amount_cents: Option<i64>,
}

/// Request for collateral add/remove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CreditCollateralRequest {
    #[serde(default)]
    pub instance_ids: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<crate::venues::StackLine>,
}

/// Collateral add/remove preview/result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditCollateralResult {
    pub added_or_removed_instances: Vec<String>,
    pub added_or_removed_stacks: Vec<String>,
    pub collateral_value_cents: i64,
    pub collateral_market_value_cents: i64,
    pub ltv_bps: i64,
    pub summary: CreditSummaryView,
}

/// Borrow preview/result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditBorrowResult {
    pub loan: CreditLoan,
    pub principal_cents: i64,
    pub origination_fee_cents: i64,
    pub net_disbursement_cents: i64,
    pub balance_after_cents: i64,
    pub ltv_bps: i64,
    pub max_ltv_bps: i64,
    pub summary: CreditSummaryView,
}

/// Borrow preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditBorrowPreview {
    pub principal_cents: i64,
    pub origination_fee_cents: i64,
    pub net_disbursement_cents: i64,
    pub collateral_value_cents: i64,
    pub collateral_market_value_cents: i64,
    pub credit_limit_cents: i64,
    pub max_borrow_cents: i64,
    pub ltv_bps: i64,
    pub max_ltv_bps: i64,
    pub daily_rate_bps: i64,
    pub house_budget_available_cents: i64,
    pub balance_after_cents: i64,
    pub executable: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Repay preview/result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditRepayResult {
    pub amount_paid_cents: i64,
    pub interest_paid_cents: i64,
    pub principal_paid_cents: i64,
    pub payoff_before_cents: i64,
    pub payoff_after_cents: i64,
    pub loan_closed: bool,
    pub collateral_released_instances: Vec<String>,
    pub collateral_released_stacks: Vec<String>,
    pub balance_after_cents: i64,
    pub summary: CreditSummaryView,
}

/// Repay preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditRepayPreview {
    pub payoff_cents: i64,
    pub accrued_interest_cents: i64,
    pub principal_cents: i64,
    pub amount_cents: i64,
    pub interest_paid_cents: i64,
    pub principal_paid_cents: i64,
    pub payoff_after_cents: i64,
    pub loan_closed: bool,
    pub balance_after_cents: i64,
    pub executable: bool,
    #[serde(default)]
    pub reason: Option<String>,
}
