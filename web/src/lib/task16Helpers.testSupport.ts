import type { CreditRatesView } from '../api/types'

export const rates: CreditRatesView = {
  difficulty: 'standard',
  base_daily_rate_bps: 100,
  effective_daily_rate_bps: 100,
  utilization_bps: 2000,
  utilization_tighten_threshold_bps: 7000,
  max_ltv_bps: 5000,
  effective_max_ltv_bps: 5000,
  margin_call_ltv_bps: 6500,
  liquidation_ltv_bps: 8000,
  grace_period_ms: 21_600_000,
  origination_fee_bps: 100,
  liquidation_discount_bps: 1500,
  house_credit_budget_cents: 10_000_000,
  house_outstanding_cents: 1_000_000,
  house_available_cents: 9_000_000,
}
