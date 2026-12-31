// Market catalog, tape, screener, order book, ladder, basket, RFQ/SOR, SSE,
// booms and auto-buy rules.

import type {
  Avatar,
  Balances,
  BoomView,
  CandleInterval,
  ContactTrust,
  Difficulty,
  JournalEntry,
  LockRules,
  NotificationItem,
  OrderKind,
  OrderSide,
  SessionInfo,
  TriggerReference,
} from './core'
import type { Locker, StickerPreview } from './inventory'

export interface MarketFacetCategory {
  id: string
  name: string
  slug: string
  order: number
  count: number
}

export interface MarketFacetRarity {
  id: string
  name: string
  color: string
  tier: number
  count: number
}

export interface MarketFacetOption {
  id: string
  name: string
  count: number
}

export interface MarketFacetsResponse {
  categories: MarketFacetCategory[]
  rarities: MarketFacetRarity[]
  collections: MarketFacetOption[]
  wears: MarketFacetOption[]
  editions: MarketFacetOption[]
  sticker_types: MarketFacetOption[]
  sticker_effects: MarketFacetOption[]
  tournaments: MarketFacetOption[]
  teams: MarketFacetOption[]
  total_skus: number
  catalog_version: string
}

export interface HallOwner {
  kind: 'profile' | 'bot' | 'venue' | string
  handle: string
  profile_id: string | null
  avatar_initials: string | null
  avatar_color: string | null
  archetype: string | null
}

export interface HallTitle {
  id: string
  name: string
  kind: string
}

export interface HallFloatEntry {
  rank: number
  instance_id: string
  sku: string
  name: string
  base_name: string
  image: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  rarity_tier: number
  collection: string | null
  collection_name: string | null
  wear: string | null
  wear_name: string | null
  edition: string | null
  float_micro: number
  min_float_micro: number
  max_float_micro: number
  float_percentile_bps: number
  float_tier?: string | null
  pattern_label: string | null
  pattern_tier: string | null
  sticker_count: number
  stickers: StickerPreview[]
  display_value_cents: number
  badges: string[]
  owner: HallOwner
}

export interface HallCraftEntry {
  rank: number
  instance_id: string
  sku: string
  name: string
  base_name: string
  image: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  wear: string | null
  wear_name: string | null
  edition: string | null
  /** Whether the SKU is a floatless unique variant. */
  floatless: boolean
  /** Actual float in micro-units (`null` for floatless instances). */
  float_micro: number | null
  pattern_label: string | null
  pattern_tier: string | null
  sticker_count: number
  sticker_slots_total: number
  full_set_bonus: boolean
  four_sticker_combo: boolean
  sticker_total_value_cents: number
  sticker_uplift_cents: number
  sticker_premium_bps: number
  stickers: StickerPreview[]
  display_value_cents: number
  owner: HallOwner
}

export interface HallCollectorEntry {
  rank: number
  profile_id: string
  name: string
  avatar: Avatar
  difficulty: Difficulty | string
  collector_score: number
  owned_instances: number
  distinct_skus: number
  stack_units: number
  started_collections: number
  completed_collections: number
  titles: HallTitle[]
  division_id: string | null
  division_name: string | null
}

export interface HallViewer {
  profile_id: string
  name: string
  avatar: Avatar
  collector_score: number
  owned_instances: number
  distinct_skus: number
  stack_units: number
  completed_collections: number
  rank: number | null
  listed: boolean
}

export interface HallStats {
  public_instances: number
  public_stacks: number
  public_owners: number
  public_profiles: number
  public_collectors: number
  sticker_instances: number
  best_float_percentile_bps: number | null
  best_float_micro: number | null
  top_value_cents: number | null
}

export interface HallOfFameResponse {
  float_museum: HallFloatEntry[]
  top_crafts: HallCraftEntry[]
  top_collectors: HallCollectorEntry[]
  stats: HallStats
  viewer: HallViewer | null
  revision: number
  world_time_ms: number
}

export interface PriceBookSourceMetadata {
  name: string
  base_url: string
  attribution: string
  caveats: string
}

export interface PriceBookCoverage {
  total_entries: number
  live_listing: number
  suggested_only: number
  unavailable: number
  illiquid_entries: number
  with_history: number
  with_24h_history: number
  with_7d_history: number
  with_30d_history: number
  with_90d_history: number
}

export interface PriceBookEntryCounts {
  total: number
  live_listing: number
  suggested_only: number
  unavailable: number
  illiquid: number
  with_history: number
  catalog_skus: number
  mapped_skus: number
  resolved_entries: number
  applied_live: number
}

export interface PriceBookFallbackCounts {
  missing_market_hash_name: number
  missing_entry: number
  suggested_only: number
  unavailable: number
  invalid_reference: number
  total: number
}

export interface PriceBookConfidenceCounts {
  pricebook_live_median: number
  catalog_heuristic_fallback: number
}

export interface MarketDataStatusResponse {
  revision: number
  world_time_ms: number
  server_time_ms: number
  available: boolean
  filename: string
  loaded_version: string | null
  loaded_sha256: string | null
  source: PriceBookSourceMetadata | null
  fetched_at: string | null
  applied_version: string | null
  applied_sha256: string | null
  applied_fetched_at: string | null
  applied_schema_version: number | null
  up_to_date: boolean
  coverage: PriceBookCoverage | null
  entry_counts: PriceBookEntryCounts
  fallback_counts: PriceBookFallbackCounts
  confidence_counts: PriceBookConfidenceCounts
  age_seconds: number | null
  stale: boolean
  stale_after_seconds: number
  market_maker?: {
    enabled: boolean
    indicative_levels: number
    executable: false
    source: 'indicative_market_maker'
    backed?: {
      enabled: boolean
      source: 'backed_market_maker'
      seeded: boolean
      actor_id: string | null
      status: string
      active_skus: number
      open_orders: number
      cash_cents: number
      escrow_cash_cents: number
      reserve_cents: number
      inventory_value_cents: number
      inventory_basis_cents: number
      exposure_cents: number
      category_max_exposure_cents: number
      drawdown_bps: number
      high_water_equity_cents: number
      equity_cents: number
      initial_capital_cents: number
      requote_interval_ticks: number
      quote_ttl_ticks: number
      last_requote_tick: number
    }
  }
}

export interface MarketMover {
  sku: string
  name: string
  category: string
  rarity: string
  image: string
  price_cents: number
  last_price_cents: number | null
  fvm_cents: number
  reference_price_cents: number
  change_24h_bps: number | null
  change_7d_bps: number | null
  volume_24h_qty: number
  sparkline: number[]
}

export interface MarketMoversResponse {
  limit: number
  gainers: MarketMover[]
  losers: MarketMover[]
  revision: number
  world_time_ms: number
}

export interface PortfolioHistorySample {
  world_time_ms: number
  net_worth_cents: number
  market_balance_cents: number
  vault_balance_cents: number
  inventory_value_cents: number
  prediction_value_cents: number
  liabilities_cents: number
  realized_pnl_cents: number
}

export interface PortfolioHistoryResponse {
  profile_id: string
  items: PortfolioHistorySample[]
  count: number
  total?: number
  limit: number
  next_cursor?: string | null
  realized_profit_cents: number
  inventory_cost_basis_cents: number
  inventory_value_cents: number
  unrealized_pnl_cents: number
  revision: number
  world_time_ms: number
}

export interface MeResponse {
  id: string
  name: string
  avatar: Avatar
  difficulty: Difficulty
  created_at_ms: number
  last_played_at_ms: number | null
  retired: boolean
  balances: Balances
  escrow: Balances
  net_worth_cents: number
  external_inflow_cents: number
  inventory_fvm_cents: number
  inventory_cost_basis_cents: number
  unrealized_pnl_cents: number
  realized_profit_cents: number
  debt_cents: number
  settings: Record<string, unknown>
  flags: string[]
  titles: string[]
  achievements: string[]
  lockers: Locker[]
  auto_file_rules: unknown[]
  lock_rules: LockRules
  contacts: Record<string, ContactTrust>
  login_streak_days?: number
  best_login_streak_days?: number
  last_login_day?: number | null
  price_alerts?: PriceAlert[]
  recent_notifications: NotificationItem[]
  recent_journal: JournalEntry[]
}

export interface TapeEntry {
  id: number
  world_time_ms: number
  revision?: number
  sku: string
  qty: number
  unit_price_cents: number
  gross_cents: number
  venue: string
  buyer_id: string
  seller_id: string
  /** Resolved public buyer/seller labels (additive). */
  buyer_label?: string | null
  seller_label?: string | null
  side: OrderSide
  trade_id?: number
  order_id?: string
  maker_order_id?: string
  related_ids?: string[]
  big_print: boolean
  fee_cents?: number
}

export interface TapeRollup {
  bucket_start_ms: number
  bucket_ms: number
  prints: number
  trades: number
  qty: number
  gross_cents: number
  fee_cents: number
  big_prints: number
  buy_qty: number
  sell_qty: number
  open_price_cents: number
  high_price_cents: number
  low_price_cents: number
  close_price_cents: number
}

export interface TapeResponse {
  items: TapeEntry[]
  total: number
  next_cursor: number | null
  limit?: number
  rollup_bucket_ms?: number | null
  rollups?: TapeRollup[]
  revision: number
  world_time_ms: number
}

export interface DemandSignal {
  score_bps: number
  label: 'heating' | 'steady' | 'cooling' | string
}

export interface MarketItemSummary {
  sku: string
  base_id: string
  name: string
  base_name: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  collection: string | null
  collection_name: string | null
  wear: string | null
  wear_name: string | null
  edition: string | null
  kind: string
  stackable: boolean
  /** Floatless unique SKU (suppress false 0.0000 floats/badges/percentiles). */
  floatless?: boolean
  /** Additive server predicate: stackable or floatless unique (bulk-buyable). */
  bulk_purchasable?: boolean
  image: string
  liquidity_tier: string
  tags: string[]
  provenance_class: string
  provenance_eligible: boolean
  min_float_micro: number | null
  max_float_micro: number | null
  seed_price_cents: number
  reference_price_cents: number
  fvm_cents: number
  confidence_bps: number
  last_price_cents: number | null
  best_bid_cents: number | null
  best_bid_qty?: number | null
  best_ask_cents: number | null
  best_ask_qty?: number | null
  mid_cents: number | null
  spread_bps: number | null
  change_24h_bps: number | null
  change_7d_bps: number | null
  volume_24h_qty: number
  volume_24h_gross_cents: number
  sparkline: number[]
  discount_vs_reference_bps: number | null
  demand: DemandSignal | null
  preview_float_micro?: number | null
  preview_float_percentile_bps?: number | null
  preview_float_tier?: string | null
  preview_float_badges?: string[]
  preview_wear?: string | null
  preview_edition?: string | null
  preview_stickers?: StickerPreview[]
  /** Sticker slots allowed on this SKU (5 for eligible weapon skins, including equipment; 0 for knives/gloves/agents and stacks). */
  sticker_slots?: number
  /** Remaining legal sticker slots. */
  sticker_slots_free?: number
  delivery_lock_ms?: number
  promo_purchase?: boolean
  /** Source tag of the best executable bid offer. */
  best_bid_source?: string | null
  /** Source tag of the best executable ask offer. */
  best_ask_source?: string | null
  /** Total executable bid depth units in the capped top depth. */
  bid_depth_units?: number
  /** Total executable ask depth units in the capped top depth. */
  ask_depth_units?: number
  /** Number of executable bid levels in the capped top depth. */
  bid_level_count?: number
  /** Number of executable ask levels in the capped top depth. */
  ask_level_count?: number
  /** Number of executable offers visible in the capped top depth. */
  offer_count?: number
  /** T38/T39 order profile flags/fees (item detail response only). */
  order_profile?: MarketOrderProfile
}

export interface MarketItemsResponse {
  items: MarketItemSummary[]
  total: number
  total_pages: number
  page: number
  per_page: number
  next_cursor?: string | null
  revision: number
  world_time_ms: number
}

export interface CatalogLookupResponse {
  items: MarketItemSummary[]
  missing: string[]
  revision: number
  world_time_ms: number
}

export interface ScreenerConditionQuery {
  field: string
  op: string
  value: string
}

export interface ScreenerScreenQuery {
  id: string
  logic: 'and' | 'or'
  conditions: ScreenerConditionQuery[]
  include_skus?: boolean
}

export interface ScreenerScreenResult {
  id: string
  total: number
  skus?: string[]
  skus_truncated?: boolean
}

export interface ScreenerRowData {
  sku: string
  name: string
  image: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  price_cents: number | null
  reference_price_cents: number
  fvm_cents: number
  discount_vs_reference_bps: number | null
  spread_bps: number | null
  change_24h_bps: number | null
  change_7d_bps: number | null
  volume_24h_gross_cents: number
  demand_label: string
  demand_score_bps: number
  confidence_bps: number
  intake_state: string
  vault_demand_label: string | null
  consensus_median_target_cents: number | null
  consensus_expected_change_bps: number | null
  consensus_bullish_bps: number | null
  consensus_confidence_bps: number | null
  consensus_low_target_cents: number | null
  consensus_high_target_cents: number | null
}

export interface ScreenerResponse {
  items: ScreenerRowData[]
  total: number
  page: number
  per_page: number
  total_pages: number
  market_count: number
  consensus_count: number
  screens: ScreenerScreenResult[]
  revision: number
  world_time_ms: number
}

export interface MarketVariantSummary {
  sku: string
  name: string
  wear: string | null
  edition: string | null
  image: string
  seed_price_cents: number
  reference_price_cents: number
  fvm_cents: number
  last_price_cents: number | null
  best_bid_cents: number | null
  best_ask_cents: number | null
  provenance_eligible: boolean
}

export interface MarketQuote {
  sku: string
  seed_price_cents: number
  reference_price_cents: number
  fvm_cents: number
  confidence_bps: number
  best_bid_cents: number | null
  best_ask_cents: number | null
  mid_cents: number | null
  spread_bps: number | null
  last_price_cents: number | null
  change_24h_bps: number | null
  change_7d_bps: number | null
  volume_24h_qty: number
  volume_24h_gross_cents: number
  sparkline: number[]
  high_24h_cents: number | null
  low_24h_cents: number | null
  liquidity_tier: string
}

export interface ConsensusEstimate {
  analyst_id: string
  analyst_name: string
  style: string
  target_cents: number
}

export interface ConsensusSnapshot {
  sku: string
  day: number
  current_price_cents: number
  median_target_cents: number
  low_target_cents: number
  high_target_cents: number
  expected_change_bps: number
  bullish_bps: number
  bearish_bps: number
  neutral_bps: number
  confidence_bps: number
  analyst_count: number
  estimates: ConsensusEstimate[]
  updated_at_ms: number
}

export type IndicativeSide = 'bid' | 'ask'
export type IndicativeConfidence = 'live' | 'heuristic' | 'stale'

export interface IndicativeLevel {
  side: IndicativeSide
  level: number
  price_cents: number
  qty: number
}

export interface IndicativeBook {
  sku: string
  executable: false
  source: 'indicative_market_maker'
  mid_cents: number
  spread_bps: number
  confidence: IndicativeConfidence
  liquidity_tier: string
  supply_tier: string | null
  levels: IndicativeLevel[]
}

export interface MarketDepthOffer {
  quote_id?: string | null
  order_id?: string | null
  owner_actor_id: string
  owner_label: string
  source: string
  price_cents: number
  qty: number
  executable: boolean
  generation: number
  revision: number
  issued_tick: number
  expires_tick: number
  ttl_ticks: number
  expires_at_ms: number
  level: number
}

export interface MarketDepthLevel {
  level: number
  price_cents: number
  qty: number
  cumulative_qty: number
  order_count: number
  offers: MarketDepthOffer[]
}

export interface MarketDepthBook {
  sku: string
  executable: boolean
  source: string
  generation: number
  revision: number
  mid_cents: number | null
  spread_bps: number | null
  bids: MarketDepthLevel[]
  asks: MarketDepthLevel[]
}

export interface MarketItemDetail extends MarketItemSummary {
  description: string | null
  variants: MarketVariantSummary[]
  recent_trades: TapeEntry[]
  stats: MarketQuote
  consensus: ConsensusSnapshot | null
  indicative_book?: IndicativeBook | null
  executable_book?: MarketDepthBook | null
  revision: number
  world_time_ms: number
}

export interface BookLevel {
  price_cents: number
  qty: number
  order_count: number
  cumulative_qty: number
  own_qty: number
  market_maker_qty?: number
  market_maker_order_count?: number
}

export interface OrderView {
  id: string
  owner_id: string
  sku: string
  display_name?: string | null
  side: OrderSide
  kind: OrderKind | string
  price_cents: number | null
  qty: number
  filled_qty: number
  remaining_qty: number
  status: 'open' | 'partially_filled' | 'filled' | 'cancelled' | string
  created_at_ms: number
  updated_at_ms: number
  ladder_id: string | null
  iceberg_id: string | null
  escrow_cash_cents: number
  escrow_units: number
  filled_notional_cents: number
  average_fill_price_cents: number | null
  owner_kind?: string
  is_market_maker?: boolean
  trigger_price_cents?: number | null
  trigger_reference?: TriggerReference | null
  trail_offset_bps?: number | null
  trail_extreme_cents?: number | null
  triggered?: boolean
  activated_order_id?: string | null
  peg_offset_bps?: number | null
  pending_until_tick?: number | null
}

export interface OrderBookResponse {
  sku: string
  bids: BookLevel[]
  asks: BookLevel[]
  best_bid_cents: number | null
  best_ask_cents: number | null
  mid_cents: number | null
  spread_bps: number | null
  last_price_cents: number | null
  reference_price_cents: number
  fvm_cents: number
  own_orders: OrderView[]
  indicative_book?: IndicativeBook | null
  executable_book?: MarketDepthBook | null
  revision: number
  world_time_ms: number
}

export interface Candle {
  tick: number
  start_ms: number
  open_cents: number
  high_cents: number
  low_cents: number
  close_cents: number
  volume_qty: number
  volume_gross_cents: number
  trades: number
}

export interface CandlesResponse {
  sku: string
  interval: CandleInterval
  tick_ms: number
  items: Candle[]
  reference_price_cents: number
  fvm_cents: number
  limit?: number
  next_cursor?: string | null
  rollup_bucket_ticks?: number
  source_count?: number
  volume_qty?: number
  volume_gross_cents?: number
  trades?: number
  world_time_ms: number
}

export interface OrderRequest {
  kind: OrderKind
  side: OrderSide
  sku: string
  price_cents?: number | null
  qty: number
  tip_qty?: number | null
  instance_ids?: string[] | null
  max_price_per_unit_cents?: number | null
  min_price_per_unit_cents?: number | null
  quote_id?: string | null
  expected_generation?: number | null
  max_slippage_bps?: number | null
  max_price_cents?: number | null
  min_price_cents?: number | null
  trigger_price_cents?: number | null
  trigger_on?: TriggerReference | null
  trail_offset_bps?: number | null
  peg_offset_bps?: number | null
}

export interface OrderPreviewLevel {
  level?: number
  price_cents: number
  qty: number
  cumulative_qty?: number
  gross_cents: number
  owner_labels?: string[]
  quote_ids?: string[]
  sources?: string[]
}

export interface OrderPreview {
  kind: string
  side: OrderSide
  sku: string
  qty: number
  price_cents: number | null
  tip_qty: number | null
  confirm_price_cents: number | null
  best_price_cents: number | null
  average_fill_price_cents: number | null
  worst_fill_price_cents: number | null
  slippage_bps: number
  immediate_fill_qty: number
  immediate_gross_cents: number
  fee_cents: number
  net_proceeds_cents: number
  resting_qty: number
  resting_notional_cents: number
  estimated_gross_cents: number
  escrow_required_cents: number
  escrow_required_units: number
  lock_ms: number
  unlock_at_ms: number | null
  available_cash_cents: number
  levels: OrderPreviewLevel[]
  self_match_skipped: boolean
  weighted_average_price_cents?: number | null
  partial_fill?: boolean
  unfilled_qty?: number
  selected_quote_id?: string | null
  quote_generation?: number
  book_source?: string
  trigger_price_cents?: number | null
  trigger_reference?: TriggerReference | null
  trail_offset_bps?: number | null
  peg_offset_bps?: number | null
  pegged_price_cents?: number | null
  latency_ticks?: number
  queue_ttl_ticks?: number
  buyer_fee_cents?: number
  taker_fee_bps?: number
  maker_fee_bps?: number
  maker_rebate_bps?: number
  trade_hold_profile?: string
  trade_hold_ms?: number
}

export interface OrderPreviewResponse extends OrderPreview {
  revision: number
  world_time_ms: number
}

export interface TradeView {
  tape_id: number
  trade_id: number
  world_time_ms: number
  sku: string
  qty: number
  unit_price_cents: number
  gross_cents: number
  fee_cents: number
  buyer_id: string
  buyer_label?: string | null
  seller_id: string
  seller_label?: string | null
  side: OrderSide
  order_id: string
  maker_order_id: string | null
  big_print: boolean
  unlock_at_ms: number | null
  buyer_fee_cents?: number
  seller_fee_cents?: number
  maker_rebate_cents?: number
}

export interface MarketRfqConfigView {
  max_open_requests_per_agent: number
  request_ttl_ticks: number
  min_quote_size_units: number
  max_quote_size_units: number
  max_quotes_per_request: number
  price_improvement_cap_bps: number
  exposure_cap_cents: number
}

export interface MarketStreamConfigView {
  max_queue_events: number
  event_ttl_ticks: number
  max_events_per_tick: number
  heartbeat_ticks: number
}

export interface RfqRequestInput {
  sku: string
  side: OrderSide
  qty: number
  price_cents: number
  client_request_id?: string | null
}

export interface RfqQuoteInput {
  price_cents: number
  qty?: number | null
  client_quote_id?: string | null
}

export interface RfqRequestView {
  id: string
  sku: string
  side: OrderSide
  qty: number
  price_cents: number
  status: string
  requester_label: string
  mine: boolean
  quote_count: number
  created_at_ms: number
  expires_at_ms: number
}

export interface RfqQuoteView {
  id: string
  request_id: string
  sku: string
  side: OrderSide
  qty: number
  price_cents: number
  status: string
  provider_label: string
  requester_label: string
  mine: boolean
  created_at_ms: number
  expires_at_ms: number
  escrow_cash_cents: number
  escrow_units: number
}

export interface RfqTradeView {
  id: string
  request_id: string
  quote_id: string
  sku: string
  qty: number
  price_cents: number
  gross_cents: number
  buyer_label: string
  seller_label: string
  buyer_fee_cents: number
  seller_fee_cents: number
  maker_rebate_cents: number
  tape_id: number
  trade_id: number
  executed_at_ms: number
  attribution: string
}

export interface MarketRfqViewResponse {
  enabled: boolean
  requests: RfqRequestView[]
  quotes: RfqQuoteView[]
  trades: RfqTradeView[]
  revision: number
  world_time_ms: number
}

export interface MarketRfqRequestResponse {
  revision: number
  world_time_ms: number
  request: RfqRequestView
}

export interface MarketRfqQuoteResponse {
  revision: number
  world_time_ms: number
  quote: RfqQuoteView
}

export interface MarketRfqAcceptResponse {
  revision: number
  world_time_ms: number
  trade: RfqTradeView
  fill: TradeView
}

export interface SorRequest {
  sku: string
  side: OrderSide
  qty: number
  limit_price_cents?: number | null
  fee_bps?: number | null
  exclude_owner_id?: string | null
  include_derived?: boolean
}

export interface SorLevel {
  price_cents: number
  qty: number
  gross_cents: number
  fee_cents: number
  net_cents: number
  sources: string[]
  owner_labels: string[]
  quote_ids: string[]
}

export interface SorPreview {
  sku: string
  side: OrderSide
  qty_requested: number
  qty_filled: number
  qty_unfilled: number
  fee_bps: number
  gross_cents: number
  fee_cents: number
  net_cents: number
  average_price_cents: number | null
  average_net_price_cents: number | null
  limit_price_cents: number | null
  levels: SorLevel[]
  sources: string[]
  fully_routed: boolean
  ownership_excluded: boolean
  derived_included: boolean
}

export interface MarketSorPreviewResponse {
  revision: number
  world_time_ms: number
  preview: SorPreview
}

export interface MarketOrderProfile {
  advanced_orders_enabled: boolean
  pegged_orders_enabled: boolean
  stop_orders_enabled: boolean
  trailing_stop_enabled: boolean
  maker_fee_bps: number
  taker_fee_bps: number
  maker_rebate_bps: number
  latency_ticks: number
  max_latency_ticks: number
  max_working_orders_per_agent: number
  max_queue_depth_per_level: number
  queue_ttl_ticks: number
  trade_hold_profile: string
  trade_hold_ms: number
  max_pegged_offset_bps: number
  max_stop_slippage_bps: number
  trigger_check_interval_ticks: number
  rfq_enabled: boolean
  stream_enabled: boolean
  rfq: MarketRfqConfigView
  stream: MarketStreamConfigView
}

export interface IcebergView {
  id: string
  owner_id: string
  sku: string
  display_name?: string | null
  side: OrderSide
  price_cents: number
  tip_qty: number
  total_qty: number
  filled_qty: number
  hidden_qty: number
  current_order_id: string | null
  status: string
  created_at_ms: number
  cancelled_at_ms: number | null
}

export interface PlaceOrderResponse {
  revision: number
  world_time_ms: number
  order: OrderView
  iceberg: IcebergView | null
  trades: TradeView[]
}

export interface CancelOrderResponse {
  revision: number
  world_time_ms: number
  order: OrderView
  cancelled: boolean
  released_cents: number
  released_units: number
  iceberg: IcebergView | null
}

export interface LadderChildView {
  order_id: string
  price_cents: number
  qty: number
  filled_qty: number
  remaining_qty: number
  status: string
}

export interface LadderView {
  id: string
  owner_id: string
  sku: string
  display_name?: string | null
  side: OrderSide
  total_qty: number
  start_price_cents: number
  end_price_cents: number
  steps: number
  distribution: string
  created_at_ms: number
  cancelled: boolean
  cancelled_at_ms: number | null
  status: string
  filled_qty: number
  remaining_escrow_cents: number
  remaining_escrow_units: number
  children: LadderChildView[]
}

export interface MyOrdersResponse {
  items: OrderView[]
  total: number
  ladders: LadderView[]
  icebergs: IcebergView[]
  revision: number
  world_time_ms: number
}

export interface LadderRequest {
  side: OrderSide
  sku: string
  total_qty: number
  start_price_cents?: number | null
  end_price_cents?: number | null
  steps: number
  distribution: 'equal' | 'linear' | 'exponential' | 'manual'
  quantities?: number[] | null
  prices_cents?: number[] | null
  instance_ids?: string[] | null
}

export interface LadderChildPreview {
  index: number
  price_cents: number
  qty: number
  gross_cents: number
  immediate_fill_qty: number
  fee_cents: number
  escrow_required_cents: number
}

export interface LadderPreview {
  side: OrderSide
  sku: string
  total_qty: number
  steps: number
  distribution: string
  children: LadderChildPreview[]
  total_gross_cents: number
  total_fee_cents: number
  total_escrow_required_cents: number
  total_escrow_required_units: number
}

export interface LadderPreviewResponse extends LadderPreview {
  revision: number
  world_time_ms: number
}

export interface PlaceLadderResponse {
  revision: number
  world_time_ms: number
  ladder: LadderView
  orders: OrderView[]
  trades: TradeView[]
}

export interface CancelLadderResponse {
  revision: number
  world_time_ms: number
  ladder: LadderView
  cancelled_orders: number
  released_cents: number
  released_units: number
}

export interface BasketLeg {
  kind: 'limit' | 'market' | 'iceberg' | 'ladder' | 'cancel_order' | 'cancel_ladder'
  side?: OrderSide
  sku?: string
  price_cents?: number | null
  qty?: number
  tip_qty?: number | null
  instance_ids?: string[] | null
  max_price_per_unit_cents?: number | null
  min_price_per_unit_cents?: number | null
  ladder?: LadderRequest
  order_id?: string
  ladder_id?: string
}

export interface BasketRequest {
  stop_on_failure: boolean
  legs: BasketLeg[]
}

export interface EngineErrorInfo {
  code: string
  message: string
}

export interface BasketLegPreview {
  index: number
  kind: string
  sku: string | null
  ok: boolean
  skipped: boolean
  error: EngineErrorInfo | null
  order_preview: OrderPreview | null
  ladder_preview: LadderPreview | null
  cancel_target: string | null
}

export interface BasketPreview {
  stop_on_failure: boolean
  legs: BasketLegPreview[]
  total_estimated_cost_cents: number
  total_estimated_proceeds_cents: number
  total_fees_cents: number
  failure_count: number
  all_ok: boolean
}

export interface BasketPreviewResponse extends BasketPreview {
  revision: number
  world_time_ms: number
}

export interface BasketLegResult {
  index: number
  kind: string
  sku: string | null
  status: 'executed' | 'failed' | 'skipped' | string
  error: EngineErrorInfo | null
  order: OrderView | null
  ladder: LadderView | null
  iceberg: IcebergView | null
  released_cents: number
  released_units: number
  trades: TradeView[]
}

export interface BasketExecuteResponse {
  revision: number
  world_time_ms: number
  stop_on_failure: boolean
  legs: BasketLegResult[]
  executed: number
  failed: number
  skipped: number
}

export interface WatchlistResponse {
  revision: number
  world_time_ms: number
  items: string[]
  total: number
  toggle?: { sku: string; watched: boolean; items: string[] }
}

export interface PriceAlert {
  sku: string
  above_cents: number | null
  below_cents: number | null
  above_triggered: boolean
  below_triggered: boolean
}

export interface PriceAlertResponse {
  revision: number
  world_time_ms: number
  items: PriceAlert[]
  total: number
  alert?: PriceAlert | null
  removed?: boolean | null
}

export interface SseEventBase {
  type: string
  revision: number
  world_time_ms?: number
}

export interface SseRevisionEvent extends SseEventBase {
  type: 'revision'
  reason?: string
  profile_id?: string
}

export interface SseSessionEvent extends SseEventBase {
  type: 'session'
  reason: string
  active: SessionInfo | null
  speed: number
  world_time_ms: number
  ended_session_id?: string
  ended_profile_id?: string
  catching_up?: boolean
  offline_ticks?: number
  offline_report_ready?: boolean
}

export interface SseTickEvent extends SseEventBase {
  type: 'tick'
  world_time_ms: number
  ticks?: number
  speed: number
  session_id?: string
  profile_id?: string
  reason?: string
}

export interface SseNotificationEvent extends SseEventBase {
  type: 'notification'
  profile_id: string
  notification: { id: number; kind: string; title: string; message: string }
  world_time_ms: number
}

export interface SseCatchupEvent extends SseEventBase {
  type: 'catchup_progress'
  processed_ticks: number
  total_ticks: number
  progress_bps: number
  world_time_ms: number
  target_world_time_ms: number
}

export interface SseOfflineReportEvent extends SseEventBase {
  type: 'offline_report'
  ready: boolean
  profile_id: string | null
  world_time_ms: number
}

export interface SseResyncRequiredEvent extends SseEventBase {
  type: 'resync_required'
  reason?: string
  world_time_ms: number
  speed: number
  active_session: SessionInfo | null
  current_event_id?: string
}

export type SseEvent =
  | SseRevisionEvent
  | SseSessionEvent
  | SseTickEvent
  | SseNotificationEvent
  | SseCatchupEvent
  | SseOfflineReportEvent
  | SseResyncRequiredEvent
  | SseEventBase

export interface BoomHistoryRecord {
  id: string
  template_id: string
  kind: string
  title: string
  started_at_ms: number
  ended_at_ms: number
  categories: string[]
  collections: string[]
  targets: string[]
  reference_applied_bps: number
  demand_applied_bps: number
  supply_injected_qty: number
  promo_campaign_id: string | null
  is_bust: boolean
}

export interface BoomUpcomingView {
  scheduled_at_ms: number
  countdown_ms: number
  title: string
  description: string
}

export interface BoomMoverView {
  sku: string
  name: string
  category: string
  rarity: string
  image: string
  price_cents: number
  last_price_cents: number | null
  fvm_cents: number
  reference_price_cents: number
  change_24h_bps: number | null
  change_7d_bps: number | null
  volume_24h_qty: number
  sparkline: number[]
  in_active_boom: boolean
}

export interface BoomsOverviewResponse {
  revision: number
  world_time_ms: number
  active: BoomView[]
  upcoming: BoomUpcomingView[]
  next_boom_due_ms: number | null
  history: BoomHistoryRecord[]
  gainers: BoomMoverView[]
  sticker_gainers: BoomMoverView[]
}

export interface AutoBuyRuleTrigger {
  at_ms: number
  tick_index: number
  sku: string
  qty: number
  unit_price_cents: number
  gross_cents: number
  order_id: string
  maker_order_id: string
  tape_id: number
  trade_id: number
}

export interface AutoBuyRule {
  id: string
  label: string
  enabled: boolean
  sku: string | null
  base_id: string | null
  wear: string | null
  edition: string | null
  float_min_micro: number | null
  float_max_micro: number | null
  float_percentile_max_bps: number | null
  pattern_tier: string | null
  phase: string | null
  min_stickers: number | null
  max_stickers: number | null
  required_sticker_sku: string | null
  required_sticker_slot: number | null
  certified_only: boolean
  featured_only: boolean
  crafted_only: boolean
  max_unit_price_cents: number
  min_discount_bps: number | null
  max_qty_per_fill: number
  total_qty: number
  budget_cents: number
  spent_cents: number
  filled_qty: number
  cooldown_ms: number
  expires_at_ms: number | null
  created_at_ms: number
  updated_at_ms: number
  last_trigger_at_ms: number | null
  trigger_count: number
  triggers: AutoBuyRuleTrigger[]
  status: string
  remaining_budget_cents: number
  remaining_qty: number
  target_name: string
}

export interface AutoBuyRuleRequest {
  label: string
  enabled?: boolean
  sku?: string | null
  base_id?: string | null
  wear?: string | null
  edition?: string | null
  float_min_micro?: number | null
  float_max_micro?: number | null
  float_percentile_max_bps?: number | null
  pattern_tier?: string | null
  phase?: string | null
  min_stickers?: number | null
  max_stickers?: number | null
  required_sticker_sku?: string | null
  required_sticker_slot?: number | null
  certified_only?: boolean
  featured_only?: boolean
  crafted_only?: boolean
  max_unit_price_cents: number
  min_discount_bps?: number | null
  max_qty_per_fill?: number
  total_qty?: number
  budget_cents: number
  cooldown_ms?: number
  expires_at_ms?: number | null
}

export type AutoBuyRuleUpdate = Partial<AutoBuyRuleRequest>

export interface AutoBuyRulesResponse {
  revision: number
  world_time_ms: number
  total: number
  items: AutoBuyRule[]
  rule?: AutoBuyRule | null
  removed?: boolean | null
}
