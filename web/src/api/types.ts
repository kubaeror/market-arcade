/**
 * Hand-maintained TypeScript contracts mirroring docs/API.md (the Rust server
 * DTOs are authoritative). The browser only renders these server-computed
 * values; it never derives prices, odds, balances or outcomes.
 */

export type Difficulty = 'casual' | 'standard' | 'hardcore'
export type Wallet = 'market' | 'vault'
export type OrderSide = 'buy' | 'sell'
export type OrderKind = 'limit' | 'market' | 'iceberg'
export type CandleInterval = '5m' | '1h' | '1d'
export type MarketSort =
  | 'best_price'
  | 'price_asc'
  | 'price_desc'
  | 'biggest_discount'
  | 'biggest_spread'
  | 'newly_listed'
  | 'top_volume'

export interface ErrorEnvelope {
  error: {
    code: string
    message: string
    [key: string]: unknown
  }
}

export interface Avatar {
  initials: string
  color: string
}

export interface SessionInfo {
  session_id: string
  profile_id: string
  profile_name: string
  speed: number
  started_at_ms: number
  last_heartbeat_ms: number
  catching_up: boolean
  action_count?: number
}

export interface ProfileSummary {
  id: string
  name: string
  avatar: Avatar
  difficulty: Difficulty
  created_at_ms: number
  last_played_at_ms: number | null
  net_worth_cents: number
}

export interface ActiveProfileSummary {
  id: string
  name: string
  avatar: Avatar
  difficulty: Difficulty
}

export interface Category {
  id: string
  name: string
  slug: string
  order: number
}

export interface FeeTier {
  below_gross_cents: number | null
  rate_bps: number
}

export interface DifficultyInfo {
  id: Difficulty
  name: string
  description: string
  starting_market_cents: number
  starting_vault_cents: number
  seller_fee_tiers: FeeTier[]
  vault_base_markup_bps: number
  vault_base_buyback_margin_bps: number
}

export interface ClockInfo {
  tick_ms: number
  speed_presets: number[]
  offline_catchup_speed: number
  heartbeat_seconds: number
  inactive_end_seconds: number
}

export interface CatalogCounts {
  categories: number
  rarities: number
  collections: number
  base_items: number
  skus: number
  containers: number
}

export interface ContentCounts {
  contacts: number
  quests: number
  titles: number
  world_events: number
  flash_events: number
  macro_events: number
  predictions: number
  rival_challenges: number
  firms: number
  office_items: number
}

export interface BootstrapResponse {
  catalog_version: string
  content_version: string
  catalog_counts: CatalogCounts
  content_counts: ContentCounts
  categories: Category[]
  difficulties: DifficultyInfo[]
  clock: ClockInfo
  active_session: SessionInfo | null
  server_time_ms: number
}

export interface IndexSummary {
  index_value_micros: number
  change_24h_bps: number
  change_7d_bps: number
  breadth_bps: number
  volume_gross_cents: number
  regime: string
}

export interface MacroState {
  external_demand_multiplier_bps: number
  supply_multiplier_bps: number
  trade_lock_multiplier_bps: number
  market_fee_cut_bps: number
  exchange_fee_cut_bps: number
  intake_quota_multiplier_bps: number
  bot_quote_multiplier_bps: number
  sentiment_shift_bps: number
  liquidity_condition: string
  season: string
  active_macro_ids: string[]
}

export interface WorldEvent {
  id: string
  template_id: string
  kind: string
  name: string
  description: string
  tier: string
  source: string
  start_at_ms: number
  end_at_ms: number
  announced_at_ms?: number
  params?: unknown
  targets: string[]
  categories: string[]
  summary: string
  headline: string
  effects?: Record<string, unknown>
  news_id?: string | null
  finalized?: boolean
}

export interface CatchupProgress {
  profile_id: string
  total_ticks: number
  processed_ticks: number
  progress_bps: number
  world_time_ms: number
  target_world_time_ms: number
  elapsed_real_ms: number
  game_ms: number
  start_real_ms: number
  target_real_ms: number
}

export interface CatchupRecord {
  elapsed_real_ms: number
  game_ms: number
  ticks: number
  completed_at_ms: number
  world_time_ms: number
}

export interface WorldStatusResponse {
  world_time_ms: number
  revision: number
  server_time_ms: number
  active_session: SessionInfo | null
  active_profile_id: string | null
  active_profile_name: string | null
  speed: number
  session_ended_at_ms: number | null
  catching_up: boolean
  ticks_processed: number
  catalog_version: string
  content_version: string
  last_catchup: CatchupRecord | null
  week_index: number
  day_index: number
  active_event_kinds: string[]
  active_events: WorldEvent[]
  macro_state: MacroState
  macro_modifiers: Record<string, number>
  catchup_progress: CatchupProgress | null
  regime: string
  regime_probabilities_bps: Record<string, number>
  index_summary: IndexSummary
}

export interface ProfilesResponse {
  items: ProfileSummary[]
  total: number
  active_session: SessionInfo | null
  revision: number
  server_time_ms: number
}

export interface CreateProfileRequest {
  name: string
  difficulty: Difficulty
  avatar?: Avatar
}

export interface CreateProfileResponse {
  revision: number
  profile: ProfileSummary
}

export interface OfflineCatchup {
  elapsed_real_ms: number
  game_ms: number
  ticks: number
  world_time_ms: number
}

export interface OfflineReportSummary {
  profile_id: string
  generated_at_ms: number
  elapsed_real_ms: number
  elapsed_game_ms: number
  ticks: number
  net_worth_before_cents: number
  net_worth_after_cents: number
  balances_after: Balances
  realized_pnl_delta_cents: number
  unrealized_pnl_delta_cents: number
  fills_count: number
  headlines_count: number
  watchlist_alert_count: number
  liquidation_count: number
  quiet_leak_count: number
  acknowledged: boolean
}

export interface SelectSessionRequest {
  profile_id: string
  replace?: boolean
}

export interface SelectSessionResponse {
  revision: number
  session: SessionInfo
  profile: ProfileSummary
  offline: OfflineCatchup
  world_time_ms: number
  offline_report: OfflineReportSummary | null
  offline_report_pending: boolean
}

export interface LeaveSessionResponse {
  revision: number
  session_ended_at_ms: number | null
  world_time_ms: number
}

export interface HeartbeatResponse {
  ok: boolean
  revision: number
  world_time_ms: number
  session: Partial<SessionInfo>
  server_time_ms: number
}

export interface SpeedResponse {
  revision: number
  speed: number
  world_time_ms: number
}

export interface Balances {
  market_cents: number
  vault_cents: number
}

export interface NotificationItem {
  id: number
  at_ms: number
  world_time_ms: number
  kind: string
  title: string
  message: string
  read: boolean
}

export interface JournalEntry {
  id: number
  at_ms: number
  world_time_ms: number
  kind: string
  text: string
}

export interface Locker {
  id: string
  name: string
  icon: string
  color: string
}

export interface ContactTrust {
  xp: number
  level: number
  unlocked: boolean
}

export interface LockRules {
  purchase_lock_ms: number
  reward_lock_ms: number
  offer_expiry_ms: number
  trade_lock_multiplier_default_bps: number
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
  debt_cents: number
  settings: Record<string, unknown>
  flags: string[]
  titles: string[]
  achievements: string[]
  lockers: Locker[]
  auto_file_rules: unknown[]
  lock_rules: LockRules
  contacts: Record<string, ContactTrust>
  recent_notifications: NotificationItem[]
  recent_journal: JournalEntry[]
}

export interface RedeemCodeResponse {
  revision: number
  code: string
  wallet: Wallet
  amount_cents: number
  balance_cents: number
  net_worth_cents: number
  remaining_redemptions: number
  ledger_entry_id: number
  notification_id: number
}

/** Public tape entry (also embedded in detail recent_trades and trades responses). */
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
  side: OrderSide
  trade_id?: number
  order_id?: string
  maker_order_id?: string
  related_ids?: string[]
  big_print: boolean
  fee_cents?: number
}

export interface TapeResponse {
  items: TapeEntry[]
  total: number
  next_cursor: number | null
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
  best_ask_cents: number | null
  mid_cents: number | null
  spread_bps: number | null
  change_24h_bps: number | null
  change_7d_bps: number | null
  volume_24h_qty: number
  volume_24h_gross_cents: number
  sparkline: number[]
  discount_vs_reference_bps: number | null
  demand: DemandSignal | null
}

export interface MarketItemsResponse {
  items: MarketItemSummary[]
  total: number
  total_pages: number
  page: number
  per_page: number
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

export interface MarketItemDetail extends MarketItemSummary {
  description: string | null
  variants: MarketVariantSummary[]
  recent_trades: TapeEntry[]
  stats: MarketQuote
  consensus: ConsensusSnapshot | null
  revision: number
  world_time_ms: number
}

export interface BookLevel {
  price_cents: number
  qty: number
  order_count: number
  cumulative_qty: number
  own_qty: number
}

export interface OrderView {
  id: string
  owner_id: string
  sku: string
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
}

export interface OrderPreviewLevel {
  price_cents: number
  qty: number
  gross_cents: number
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
  seller_id: string
  side: OrderSide
  order_id: string
  maker_order_id: string | null
  big_print: boolean
  unlock_at_ms: number | null
}

export interface IcebergView {
  id: string
  owner_id: string
  sku: string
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

export interface InventoryItem {
  kind: 'stack' | 'instance' | string
  id: string
  instance_id: string | null
  stack_id: string | null
  sku: string
  base_id: string
  name: string
  base_name: string
  image: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  collection: string | null
  collection_name: string | null
  qty: number
  float_micro: number | null
  wear: string | null
  wear_name: string | null
  edition: string | null
  pattern_label: string | null
  pattern_tier: string | null
  stickers: unknown[]
  locked: boolean
  lock_kind: string | null
  unlock_at_ms: number | null
  escrow_order_id: string | null
  status: 'available' | 'locked' | 'listed' | string
  cost_basis_cents: number
  unit_cost_cents: number
  value_cents: number
  unit_value_cents: number
  pnl_cents: number
  acquired_at_ms?: number
  source?: string
  locker_id?: string | null
  effective_locker_id?: string | null
  tags?: string[]
  provenance_eligible?: boolean
}

export interface InventoryResponse {
  items: InventoryItem[]
  total: number
  instance_count?: number
  stack_count?: number
  total_units?: number
  total_value_cents?: number
  total_cost_basis_cents?: number
  total_pnl_cents?: number
  revision: number
  world_time_ms: number
}

export interface Contact {
  id: string
  name: string
  nickname: string
  role: string
  firm: string
  bio: string
  avatar: { initials: string; color: string; accent: string }
  services: string[]
  patron_of: string[]
  ally_of: string[]
  unlocked: boolean
  level: number
  xp: number
  unread_count: number
}

export interface ContactsResponse {
  items: Contact[]
  total: number
  revision: number
  world_time_ms: number
}

export interface KnownEvent {
  template_id: string
  kind: string
  name: string
  description: string
  starts_at_ms: number
  ends_at_ms: number
  active: boolean
  period_days?: number
  offset_days?: number
  related_skus?: string[]
}

export interface CalendarResponse {
  revision: number
  world_time_ms: number
  current_week_index: number
  current_week_number: number
  current_day_index: number
  day_of_week: number
  armory_rotation_index: number
  next_day_ms: number
  next_week_ms: number
  next_armory_rotation_ms: number
  next_operation_ms: number
  next_major_ms: number
  known_events: KnownEvent[]
  active_events: WorldEvent[]
  active_event_kinds: string[]
  macro_state: MacroState
  macro_modifiers: Record<string, number>
}

export interface OfflineReport {
  profile_id: string
  generated_at_ms: number
  elapsed_real_ms: number
  elapsed_game_ms: number
  ticks: number
  start_world_ms: number
  end_world_ms: number
  balances_before: Balances
  balances_after: Balances
  net_worth_before_cents: number
  net_worth_after_cents: number
  external_inflow_delta_cents: number
  realized_pnl_delta_cents: number
  unrealized_pnl_delta_cents: number
  fees_paid_cents: number
  fills: unknown[]
  headlines: Array<{ id?: string; headline?: string; title?: string }>
  watchlist_alerts: unknown[]
  promos: string[]
  regime_changes: string[]
  gazette_issues: number[]
  armory_events: string[]
  liquidation_events: string[]
  margin_events: string[]
  quiet_leaks: unknown[]
  locker_events: string[]
  notifications: Array<{ title?: string; message?: string }>
  acknowledged: boolean
}

export interface OfflineReportResponse {
  revision: number
  world_time_ms: number
  report: OfflineReport | null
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
  code?: string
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

export type SseEvent =
  | SseRevisionEvent
  | SseSessionEvent
  | SseTickEvent
  | SseNotificationEvent
  | SseCatchupEvent
  | SseOfflineReportEvent
  | SseEventBase
