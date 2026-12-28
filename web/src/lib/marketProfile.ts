import type { MarketOrderProfile } from '../api/types'

/** Safe default profile used before/without the server feature flags: all
 * advanced order types, RFQ and streaming are disabled and legacy fees/locks
 * apply unchanged. */
export const DEFAULT_MARKET_ORDER_PROFILE: MarketOrderProfile = {
  advanced_orders_enabled: false,
  pegged_orders_enabled: false,
  stop_orders_enabled: false,
  trailing_stop_enabled: false,
  maker_fee_bps: 0,
  taker_fee_bps: 300,
  maker_rebate_bps: 0,
  latency_ticks: 0,
  max_latency_ticks: 0,
  max_working_orders_per_agent: 64,
  max_queue_depth_per_level: 64,
  queue_ttl_ticks: 4,
  trade_hold_profile: 'game_30m',
  trade_hold_ms: 1_800_000,
  max_pegged_offset_bps: 500,
  max_stop_slippage_bps: 1_000,
  trigger_check_interval_ticks: 1,
  rfq_enabled: false,
  stream_enabled: false,
  rfq: {
    max_open_requests_per_agent: 5,
    request_ttl_ticks: 12,
    min_quote_size_units: 1,
    max_quote_size_units: 1_000,
    max_quotes_per_request: 5,
    price_improvement_cap_bps: 500,
    exposure_cap_cents: 5_000_000,
  },
  stream: {
    max_queue_events: 512,
    event_ttl_ticks: 12,
    max_events_per_tick: 1_000,
    heartbeat_ticks: 1,
  },
}

/** Available advanced ticket kinds for a profile. */
export function advancedTicketKinds(
  profile: MarketOrderProfile,
): Array<'stop' | 'stop_limit' | 'trailing_stop' | 'pegged'> {
  if (!profile.advanced_orders_enabled) {
    return []
  }
  const kinds: Array<'stop' | 'stop_limit' | 'trailing_stop' | 'pegged'> = []
  if (profile.stop_orders_enabled) {
    kinds.push('stop', 'stop_limit')
  }
  if (profile.stop_orders_enabled && profile.trailing_stop_enabled) {
    kinds.push('trailing_stop')
  }
  if (profile.pegged_orders_enabled) {
    kinds.push('pegged')
  }
  return kinds
}
