// Credit / Inventory Lombard DTOs.

import type { StackLine } from './core'

export interface CreditRatesView {
  difficulty: string
  base_daily_rate_bps: number
  effective_daily_rate_bps: number
  utilization_bps: number
  utilization_tighten_threshold_bps: number
  max_ltv_bps: number
  effective_max_ltv_bps: number
  margin_call_ltv_bps: number
  liquidation_ltv_bps: number
  grace_period_ms: number
  origination_fee_bps: number
  liquidation_discount_bps: number
  house_credit_budget_cents: number
  house_outstanding_cents: number
  house_available_cents: number
}

export interface CreditLoanView {
  id: string
  principal_cents: number
  accrued_interest_cents: number
  debt_cents: number
  opened_at_ms: number
  daily_rate_bps: number
  origination_fee_cents: number
  ltv_bps: number
  margin_called_at_ms: number | null
  margin_deadline_ms: number | null
  grace_active: boolean
  margin_call_ltv_bps: number
  liquidation_ltv_bps: number
}

export interface CreditCollateralItemView {
  kind: 'instance' | 'stack' | string
  id: string
  sku: string
  qty: number
  market_value_cents: number
  haircut_bps: number
  collateral_value_cents: number
}

export interface CreditSummaryView {
  actor_id: string
  loan: CreditLoanView | null
  collateral: CreditCollateralItemView[]
  collateral_value_cents: number
  collateral_market_value_cents: number
  ltv_bps: number
  credit_limit_cents: number
  available_credit_cents: number
  balance_vault_cents: number
  rates: CreditRatesView
}

export interface CreditSummaryResponse {
  revision: number
  world_time_ms: number
  summary: CreditSummaryView
}

export interface CreditRatesResponse extends CreditRatesView {
  revision: number
  world_time_ms: number
}

export interface CreditHistoryEntry {
  id: number
  at_ms: number
  kind: string
  amount_cents: number
  ltv_bps: number
  loan_id?: string | null
  note: string
}

export interface CreditHistoryResponse {
  revision: number
  world_time_ms: number
  items: CreditHistoryEntry[]
  total: number
}

export interface CreditBorrowPreview {
  principal_cents: number
  origination_fee_cents: number
  net_disbursement_cents: number
  collateral_value_cents: number
  collateral_market_value_cents: number
  credit_limit_cents: number
  max_borrow_cents: number
  ltv_bps: number
  max_ltv_bps: number
  daily_rate_bps: number
  house_budget_available_cents: number
  balance_after_cents: number
  executable: boolean
  reason: string | null
}

export interface CreditRepayPreview {
  payoff_cents: number
  accrued_interest_cents: number
  principal_cents: number
  amount_cents: number
  interest_paid_cents: number
  principal_paid_cents: number
  payoff_after_cents: number
  loan_closed: boolean
  balance_after_cents: number
  executable: boolean
  reason: string | null
}

export interface CreditCollateralPreview {
  added_or_removed_instances: string[]
  added_or_removed_stacks: string[]
  collateral_value_cents: number
  collateral_market_value_cents: number
  ltv_bps: number
  summary: CreditSummaryView
}

export interface CreditPreviewResponse {
  revision: number
  world_time_ms: number
  action: string
  preview:
    | CreditBorrowPreview
    | CreditRepayPreview
    | CreditCollateralPreview
}

export interface CreditBorrowResult {
  loan: CreditLoanView
  principal_cents: number
  origination_fee_cents: number
  net_disbursement_cents: number
  balance_after_cents: number
  ltv_bps: number
  max_ltv_bps: number
  summary: CreditSummaryView
}

export interface CreditRepayResult {
  amount_paid_cents: number
  interest_paid_cents: number
  principal_paid_cents: number
  payoff_before_cents: number
  payoff_after_cents: number
  loan_closed: boolean
  collateral_released_instances: string[]
  collateral_released_stacks: string[]
  balance_after_cents: number
  summary: CreditSummaryView
}

export interface CreditCollateralResult {
  added_or_removed_instances: string[]
  added_or_removed_stacks: string[]
  collateral_value_cents: number
  collateral_market_value_cents: number
  ltv_bps: number
  summary: CreditSummaryView
}

export interface CreditActionRequest {
  action: 'borrow' | 'repay' | 'collateral_add' | 'collateral_remove'
  principal_cents?: number | null
  amount_cents?: number | null
  instance_ids?: string[]
  stacks?: StackLine[]
}

export interface CreditBorrowRequest {
  principal_cents: number
  instance_ids?: string[]
  stacks?: Array<{ sku: string; qty: number }>
}

export interface CreditCollateralRequest {
  instance_ids?: string[]
  stacks?: Array<{ sku: string; qty: number }>
}

export interface CreditRepayRequest {
  amount_cents: number | null
}

export interface CreditBorrowResponse {
  revision: number
  world_time_ms: number
  borrowed: CreditBorrowResult
}

export interface CreditRepayResponse {
  revision: number
  world_time_ms: number
  repaid: CreditRepayResult
}

export interface CreditCollateralResponse {
  revision: number
  world_time_ms: number
  collateral: CreditCollateralResult
}
