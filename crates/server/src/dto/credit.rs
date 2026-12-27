//! Task T13 interbank credit read/action DTOs.

use serde::Serialize;

/// Public offer view with public lender label (never a raw actor id).
#[derive(Debug, Clone, Serialize)]
pub struct InterbankOfferView {
    pub id: String,
    pub lender_label: String,
    pub original_amount_cents: i64,
    pub remaining_cents: i64,
    pub daily_rate_bps: i64,
    pub tenor_days: u32,
    pub max_ltv_bps: i64,
    pub created_at_ms: i64,
    pub active: bool,
}

/// Loan view with public lender/borrower labels and collateral aggregates.
#[derive(Debug, Clone, Serialize)]
pub struct InterbankLoanView {
    pub id: String,
    pub lender_label: String,
    pub borrower_label: String,
    pub principal_cents: i64,
    pub accrued_interest_cents: i64,
    pub debt_cents: i64,
    pub daily_rate_bps: i64,
    pub opened_at_ms: i64,
    pub due_at_ms: i64,
    pub status: String,
    pub collateral_instance_count: usize,
    pub collateral_stack_count: usize,
    pub collateral_value_cents: i64,
    pub written_off_cents: i64,
    pub closed_at_ms: Option<i64>,
}

/// Interbank market summary + session-scoped offers/loans.
#[derive(Debug, Clone, Serialize)]
pub struct InterbankView {
    pub enabled: bool,
    pub agent_hooks_enabled: bool,
    pub require_collateral: bool,
    pub min_daily_rate_bps: i64,
    pub max_daily_rate_bps: i64,
    pub max_risk_premium_bps: i64,
    pub max_ltv_bps: i64,
    pub liquidation_ltv_bps: i64,
    pub max_tenor_days: u32,
    pub min_principal_cents: i64,
    pub max_principal_cents: i64,
    pub house_fee_bps: i64,
    pub offers: Vec<InterbankOfferView>,
    pub loans: Vec<InterbankLoanView>,
    pub total_principal_lent_cents: i64,
    pub total_interest_paid_cents: i64,
    pub total_house_fees_cents: i64,
    pub total_repayments_cents: i64,
    pub total_defaults: u64,
    pub total_liquidations: u64,
    pub total_bad_debt_cents: i64,
}

/// Response for `GET /api/credit/interbank`.
#[derive(Debug, Clone, Serialize)]
pub struct InterbankViewResponse {
    pub revision: u64,
    pub world_time_ms: i64,
    pub interbank: InterbankView,
}

/// Response for interbank offer open/cancel actions.
#[derive(Debug, Clone, Serialize)]
pub struct InterbankOfferResponse {
    pub revision: u64,
    pub world_time_ms: i64,
    pub offer: InterbankOfferView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled_offer_id: Option<String>,
}

/// Response for interbank draw/repay actions.
#[derive(Debug, Clone, Serialize)]
pub struct InterbankLoanResponse {
    pub revision: u64,
    pub world_time_ms: i64,
    pub loan: InterbankLoanView,
}
