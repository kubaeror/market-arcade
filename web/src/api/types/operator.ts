// Operator / Control Room DTOs: regime/float, codes, profiles, world controls
// and operator economy metrics.

import type {
  Avatar,
  Balances,
  CatchupRecord,
  Difficulty,
  SessionInfo,
  Wallet,
} from './core'

export interface RegimePoint {
  at_ms: number
  index_value_micros: number
  change_24h_bps: number
  breadth_bps: number
  volume_gross_cents: number
  regime: string
}

export interface WhaleAlert {
  id: number
  at_ms: number
  actor_id: string
  sku: string
  net_buy_units: number
  notional_cents: number
  float_share_bps: number
  note: string
}

export interface RegimeResponse {
  revision: number
  world_time_ms: number
  regime: string
  index_history: RegimePoint[]
  whale_alerts: WhaleAlert[]
  bots: {
    initialized: boolean
    difficulty: string
    active_count: number
    total_actions: number
    total_bankruptcies: number
  }
}

export interface FloatEstimate {
  sku: string
  estimated_float_units: number
  vault_stock_units: number
  minted_units?: number
  burned_units?: number
  live_units?: number
  player_units?: number
  agent_units?: number
  house_units?: number
  venue_units?: number
  unique_units?: number
  escrowed_units?: number
  locked_units?: number
  collateral_units?: number
  float_units?: number
  lazy_baseline_units?: number
  recent_buy_units: number
  recent_sell_units: number
  volume_24h_cents: number
  updated_at_ms: number
}

export interface FloatResponse {
  revision: number
  world_time_ms: number
  float: FloatEstimate
}

export interface OperatorCodeView {
  code: string
  wallet: Wallet
  amount_cents: number
  max_redemptions: number
  redemptions: number
  remaining_redemptions: number
  per_profile_once: boolean
  redeemed_by: string[]
  expires_at_ms: number | null
  note: string
  created_at_ms: number
  revoked: boolean
  revoked_at_ms: number | null
  status: 'active' | 'expired' | 'exhausted' | 'revoked' | string
}

export interface OperatorCodesResponse {
  items: OperatorCodeView[]
  total: number
  revision: number
  server_time_ms: number
}

export interface OperatorCreateCodeRequest {
  code?: string
  wallet: Wallet
  amount_cents: number
  max_redemptions?: number
  per_profile_once?: boolean
  expires_at_ms?: number | null
  note?: string
}

export interface OperatorCreateCodeResponse {
  revision: number
  code: OperatorCodeView
}

export interface OperatorRevokeCodeResponse {
  revision: number
  code: OperatorCodeView
}

export interface OperatorProfileView {
  id: string
  name: string
  avatar: Avatar
  difficulty: Difficulty
  created_at_ms: number
  last_played_at_ms: number | null
  retired: boolean
  retired_at_ms: number | null
  balances: Balances
  escrow: Balances
  net_worth_cents: number
  is_playing: boolean
}

export interface OperatorProfilesResponse {
  items: OperatorProfileView[]
  total: number
  active_session: SessionInfo | null
  revision: number
  server_time_ms: number
}

export interface OperatorRetireProfileResponse {
  revision: number
  profile: OperatorProfileView
  session_ended: boolean
}

export interface OperatorDeleteProfileResponse {
  revision: number
  deleted_profile_id: string
  deleted_profile_name: string
  session_ended: boolean
  history_preserved: boolean
}

export interface OperatorWorldResponse {
  revision: number
  schema_version: number
  seed: number
  world_time_ms: number
  created_at_ms: number
  server_time_ms: number
  ticks_processed: number
  active_session: SessionInfo | null
  session_ended_at_ms: number | null
  active_profile_count: number
  retired_profile_count: number
  profile_count: number
  code_count: number
  active_code_count: number
  ledger_entries: number
  catalog_version: string
  content_version: string
  last_catchup: CatchupRecord | null
}

export interface OperatorResetWorldResponse {
  revision: number
  seed: number
  world_time_ms: number
  server_time_ms: number
}

export interface OperatorEconomyCounters {
  successful: number
  failed: number
  skipped: number
  starved: number
}

export interface OperatorEconomySchedulerMetrics {
  total_actions: number
  starved: number
  late_skips: number
  fairness_violations: number
  fairness_ticks: number
  max_fairness_gap_ticks: number
  agent_index_rebuilds: number
  agent_slots_visited: number
  active_agents: number
  by_venue: Record<string, OperatorEconomyCounters>
  last_tick: number | null
  last_tick_total_actions: number
  last_tick_effective_actions_per_tick: number
  last_tick_fairness_overdue_agents: number
  last_tick_fairness_overdue_served: number
  last_tick_fairness_window_violations: number
  last_tick_starvation_late_skips: number
  last_tick_calendar_activity_multiplier_bps: number
  last_tick_calendar_season_index: number
  last_tick_calendar_burst_active: boolean
}

export interface OperatorEconomyDeadlinesMetrics {
  ticks: number
  stage_runs: number
  late_skips: number
  missed_stage_ticks: number
  last_tick_index: number | null
  stage_last_tick: Record<string, number>
  last_tick_stages: string[]
  last_tick_deadline_ms: number
  tick_deadline_ms: number
  catchup_deadline_ms: number
  max_catchup_ticks_per_batch: number
  fairness_window_ticks: number
}

export interface OperatorEconomySnapshotMetrics {
  schema_version: number
  codec_format_version: number
  codec: string
  header_bytes: number
  size_target_bytes: number
  last_serialized_bytes: number
  last_stored_bytes: number
  compression_ratio_bps: number
  last_journal_delta_bytes: number
  last_journal_stored_bytes: number
  last_serialize_ms: number
  last_store_save_ms: number
  last_save_duration_ms: number
  full_snapshot_serializes: number
  journal_attempted: number
  journal_succeeded: number
  journal_failed: number
  journal_skipped_unchanged: number
  journal_delta_bytes_total: number
  save_attempted: number
  save_succeeded: number
  save_failed: number
  save_skipped_unchanged: number
  save_skipped_stale: number
  tick_persist_requests: number
  tick_persist_coalesced: number
  tick_persist_flushes: number
  last_save_success_ms: number | null
  last_save_failure_ms: number | null
}

export interface OperatorEconomyTickLatency {
  batches_total: number
  ticks_total: number
  last_ms: number
  max_ms: number
  latency_ms_sum: number
}

export interface OperatorEconomyLatencyHistogram {
  count: number
  sum: number
  min: number
  max: number
  p50: number
  p95: number
  p99: number
}

export interface OperatorEconomyLatencyHistograms {
  tick_batch_total_ms: OperatorEconomyLatencyHistogram
  tick_wait_save_lock_ms: OperatorEconomyLatencyHistogram
  tick_wait_world_lock_ms: OperatorEconomyLatencyHistogram
  tick_work_ms: OperatorEconomyLatencyHistogram
  ticks_per_batch: OperatorEconomyLatencyHistogram
  tick_backlog_ticks: OperatorEconomyLatencyHistogram
  persist_save_lock_wait_ms: OperatorEconomyLatencyHistogram
  persist_serialize_ms: OperatorEconomyLatencyHistogram
  persist_store_save_ms: OperatorEconomyLatencyHistogram
  persist_total_ms: OperatorEconomyLatencyHistogram
}

export interface OperatorEconomyLatencyMetrics {
  tick: OperatorEconomyTickLatency
  commit_last_ms: number
  commit_max_ms: number
  save_last_ms: number
  serialize_last_ms: number
  histograms: OperatorEconomyLatencyHistograms
}

export interface OperatorEconomySnapshotSection {
  float_estimate_skus: number
  estimated_float_units: number
  [key: string]: number
}

export interface OperatorEconomyMarketQuality {
  catalog_skus: number
  tradable_skus: number
  coverage_bps: number
  touched_skus: number
  quoted_skus: number
  executable_skus: number
  order_count: number
  bid_depth_units: number
  ask_depth_units: number
  avg_spread_bps: number
  median_spread_bps: number
  max_spread_bps: number
  volatility_bps: number
  depth_score_bps: number
  index_value_micros: number
  index_change_24h_bps: number
  index_change_7d_bps: number
  breadth_bps: number
  regime: string
}

export interface OperatorEconomyVenueActivity {
  fills: number
  qty: number
  volume_cents: number
  fees_cents: number
}

export interface OperatorEconomyAlert {
  code: string
  severity: string
  metric: string
  observed: number
  threshold: number
  message: string
}

export interface OperatorEconomyMetricsResponse {
  revision: number
  world_time_ms: number
  server_time_ms: number
  auth_class: string
  redaction: string
  cache: { key: string; hit: boolean; max_entries: number }
  controls: {
    paused: boolean
    tick_ms: number
    max_step_ticks: number
    active_session: boolean
    catching_up: boolean
    catchup_failed: boolean
    writer_lock_healthy: boolean
    last_persistence_failed: boolean
  }
  population: {
    profiles: { active: number; retired: number; total: number }
    agents: {
      active: number
      archived: number
      known: number
      by_status: Record<string, number>
      by_archetype: Record<string, number>
      births_total: number
      deaths_total: number
      bankruptcies_total: number
      pending_replenishes: number
    }
  }
  money: {
    conservation_ok: boolean
    total_cents: number
    by_wallet: { market_cents: number; vault_cents: number }
    profiles_cents: number
    agents_cents: number
    prediction_pools_cents: number
    house_cents: number
    escrow_cents: number
    external_net_inflow_cents: number
    external_issuance_cents: number
    external_remittance_cents: number
    external_sector_balance_cents: number
    house_fees_cents: number
    minted_entrant_capital_cents: number
    minted_entrant_inventory_basis_cents: number
    minted_player_capital_cents: number
    minted_venue_seed_capital_cents: number
    minted_house_capital_cents: number
    credit_net_issuance_cents: number
    minted_investor_capital_cents?: number
    investor_buybacks_cents?: number
    conservation_residual_cents: number
    wallet_count: number
    active_agent_count: number
  }
  fees: {
    house_fees_cents: number
    profile_fees_cents: number
    agent_fees_cents: number
    predictions_fees_cents: number
    tape_seller_fees_cents: number
  }
  wealth: {
    participants: number
    profiles: number
    agents: number
    total_net_worth_cents: number
    mean_net_worth_cents: number
    min_net_worth_cents: number
    p10_net_worth_cents: number
    p25_net_worth_cents: number
    p50_net_worth_cents: number
    p75_net_worth_cents: number
    p90_net_worth_cents: number
    p99_net_worth_cents: number
    max_net_worth_cents: number
    gini_bps: number
    top_1_share_bps: number
    top_10_share_bps: number
    total_realized_pnl_cents: number
    total_unrealized_pnl_cents: number
    mean_realized_pnl_cents: number
    profitable_count: number
    losing_count: number
  }
  venues: {
    window: string
    total_fills: number
    total_volume_cents: number
    by_venue: Record<string, OperatorEconomyVenueActivity>
  }
  market_quality: OperatorEconomyMarketQuality
  supply: OperatorEconomySnapshotSection
  activity: {
    rivalry: Record<string, number>
    news: Record<string, number>
    npc_games: Record<string, number | null>
    seasonality: {
      enabled: boolean
      now_ms: number
      day_index: number
      weekday_index: number
      is_weekend: boolean
      bucket_index: number
      buckets_per_day: number
      is_peak: boolean
      season_index: number
      season_day: number
      season_days: number
      season_multiplier_bps: number
      day_multiplier_bps: number
      bucket_multiplier_bps: number
      base_activity_multiplier_bps: number
      activity_multiplier_bps: number
      campaign_active: boolean
      bursts_today: number
      max_bursts_per_day: number
      active_burst_reason: string | null
      burst_actions_cap: number
      schedule_fingerprint: string
    }
  }
  runtime: {
    snapshot: OperatorEconomySnapshotMetrics
    latency: OperatorEconomyLatencyMetrics
    scheduler: OperatorEconomySchedulerMetrics
    deadlines: OperatorEconomyDeadlinesMetrics
  }
  alerts: {
    thresholds: Record<string, number>
    items: OperatorEconomyAlert[]
  }
}

export interface OperatorEconomyPauseRequest {
  paused: boolean
  confirm: string
}

export interface OperatorEconomyPauseResponse {
  revision: number
  world_time_ms: number
  paused: boolean
  changed: boolean
}

export interface OperatorEconomyStepRequest {
  ticks: number
  confirm: string
}

export interface OperatorEconomyStepResponse {
  revision: number
  world_time_ms: number
  ticks: number
  ticks_processed: number
  paused: boolean
}

export interface OperatorEconomyPopulationRequest {
  mode: 'seed' | 'scale'
  stress?: boolean
  confirm: string
}

export interface OperatorEconomyPopulationResponse {
  revision: number
  world_time_ms: number
  mode: string
  stress: boolean
  active_agents_before: number
  active_agents_after: number
  active_delta: number
  by_archetype: Record<string, number>
  warning: string
}

export interface EconomyLedgerEntryView {
  id: number
  at_ms: number
  world_time_ms: number
  wallet: Wallet
  amount_cents: number
  balance_after_cents: number
  kind: string
  note: string
  counterparty: string | null
  profile_id?: string
  profile_name?: string | null
}

export interface EconomyLedgerResponse {
  revision: number
  world_time_ms: number
  profile_id?: string
  items: EconomyLedgerEntryView[]
  total: number
  limit: number
  next_cursor: string | null
  has_more: boolean
}
