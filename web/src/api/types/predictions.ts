// Vault Predictions markets, positions, trading and resolution DTOs.

export interface PredictionParticipationView {
  market_id: string
  archetype: string
  trades: number
  volume_cents: number
  unique_actors: number
  information_score_bps: number
  last_trade_ms: number
}

export interface PredictionDepthView {
  enabled: boolean
  records: PredictionParticipationView[]
  tracked_archetypes: number
  total_trades: number
  total_volume_cents: number
}

export type PredictionStatus = 'open' | 'closed' | 'resolved' | 'void'
export type PredictionSide = 'yes' | 'no'
export type PredictionAction = 'buy' | 'sell'

export interface PredictionPricePoint {
  at_ms: number
  price_yes_cents: number
  price_no_cents: number
  yes_reserve_micro: number
  no_reserve_micro: number
}

export interface PredictionPositionRaw {
  yes_micro: number
  no_micro: number
  yes_cost_cents: number
  no_cost_cents: number
  realized_pnl_cents: number
}

export interface PredictionMarketRaw {
  id: string
  serial: number
  template_id: string
  resolve_kind: string
  question: string
  description: string
  rules: string
  category: string
  created_at_ms: number
  close_at_ms: number
  resolve_at_ms: number
  status: PredictionStatus
  fee_bps: number
  yes_reserve_micro: number
  no_reserve_micro: number
  pool_cash_cents: number
  house_bankroll_cents: number
  price_yes_cents: number
  last_price_cents: number
  total_volume_cents: number
  total_fees_cents: number
  trade_count: number
  params: Record<string, unknown>
  observed_yes: boolean
  saw_full: boolean
  resolved_outcome: boolean | null
  resolved_at_ms: number | null
  resolution_detail: string
  total_payout_cents: number
  price_history: PredictionPricePoint[]
}

export interface PredictionMarketItem {
  market: PredictionMarketRaw
  market_id: string
  question: string
  status: PredictionStatus
  category: string
  price_yes_cents: number
  price_no_cents: number
  close_at_ms: number
  resolve_at_ms: number
  total_volume_cents: number
  my_position?: PredictionPositionRaw | null
  my_position_value_cents?: number
}

export interface PredictionTapeEntry {
  id: number
  at_ms: number
  market_id: string
  actor_id: string
  kind: string
  side: PredictionSide | null
  action: string
  shares_micro: number
  amount_cents: number
  fee_cents: number
  price_cents: number
  price_yes_cents: number
  outcome: boolean | null
  note: string
}

export interface PredictionConfig {
  fee_bps: number
  price_min_cents: number
  price_max_cents: number
  void_payout_cents: number
  max_market_payout_cents: number
  max_profile_position_cents: number
  profile_self_market_cap_bps: number
}

export interface PredictionsResponse {
  revision: number
  world_time_ms: number
  items: PredictionMarketItem[]
  total: number
  limit?: number
  next_cursor?: string | null
  prediction_tape: PredictionTapeEntry[]
  config: PredictionConfig
}

export interface PredictionDetailResponse extends PredictionMarketItem {
  revision: number
  world_time_ms: number
}

export interface PredictionHistoryResponse {
  revision: number
  world_time_ms: number
  market_id: string
  price_history: PredictionPricePoint[]
  price_history_total?: number
  price_history_truncated?: boolean
  tape: PredictionTapeEntry[]
  tape_total?: number
  limit?: number
  next_cursor?: string | null
}

export interface PredictionPositionView {
  market_id: string
  question: string
  category: string
  status: PredictionStatus
  side: PredictionSide
  shares_micro: number
  cost_basis_cents: number
  value_cents: number
  unrealized_pnl_cents: number
  price_cents: number
  close_at_ms: number
  resolve_at_ms: number
  resolved_outcome: boolean | null
}

export interface PredictionPositionsResponse {
  revision: number
  world_time_ms: number
  items: PredictionPositionView[]
  total: number
  limit?: number
  next_cursor?: string | null
  total_value_cents: number
}

export interface PredictionTradeRequest {
  market_id: string
  side: PredictionSide
  action: PredictionAction
  amount_cents?: number | null
  shares_micro?: number | null
  sell_all?: boolean
}

export interface PredictionTradePreview {
  market_id: string
  side: PredictionSide
  action: string
  amount_cents: number
  shares_micro: number
  avg_price_cents: number
  fee_cents: number
  total_debit_cents: number
  net_credit_cents: number
  new_price_yes_cents: number
  max_payout_cents: number
  balance_after_cents: number
  position_cost_after_cents: number
  cap_cents: number
}

export interface PredictionTradePreviewResponse {
  revision: number
  world_time_ms: number
  preview: PredictionTradePreview
}

export interface PredictionTradeResult {
  preview: PredictionTradePreview
  tape: PredictionTapeEntry
  realized_pnl_cents: number
  position: PredictionPositionRaw
  balance_cents: number
  market: PredictionMarketRaw
}

export interface PredictionTradeResponse {
  revision: number
  world_time_ms: number
  result: PredictionTradeResult
}
