/**
 * Shared API primitives, world/profile/catalog contracts, contacts, offline
 * reports, notifications and public legacy-lore shapes.
 */

export type Difficulty = 'casual' | 'standard' | 'hardcore'
export type Wallet = 'market' | 'vault'
export type OrderSide = 'buy' | 'sell'
export type OrderKind =
  | 'limit'
  | 'market'
  | 'iceberg'
  | 'stop'
  | 'stop_limit'
  | 'trailing_stop'
  | 'pegged'

export type TriggerReference = 'reference' | 'last' | 'trade'
export type CandleInterval = '5m' | '1h' | '1d'
export type MarketSort =
  | 'best_price'
  | 'price_asc'
  | 'price_desc'
  | 'biggest_discount'
  | 'biggest_spread'
  | 'newly_listed'
  | 'top_volume'
  | 'below_steam'
  | 'price_to_steam_asc'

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
  campaign_summary?: CampaignSummary
  games?: {
    available: boolean
    version: string | null
    case_count: number
    season_count: number
  }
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
  active_boom_kinds?: string[]
  active_booms?: BoomView[]
  campaign_summary?: CampaignSummary
}

export interface CampaignHeadline {
  id: string
  kind: string
  title: string
  badge: string
  theme: string
  accent: string
  discount_bps: number
  ends_at_ms: number
  countdown_ms: number
}

export interface CampaignSummary {
  active_campaigns: number
  upcoming_campaigns: number
  active_promos: number
  active_boom_kinds: string[]
  headline: CampaignHeadline | null
}

export interface BoomView {
  id: string
  template_id: string
  kind: string
  title: string
  description: string
  target_mode: string
  categories: string[]
  collections: string[]
  targets: string[]
  phase: string
  started_at_ms: number
  ends_at_ms: number
  countdown_ms: number
  progress_bps: number
  reference_rise_bps: number
  demand_rise_bps: number
  reference_applied_bps: number
  demand_applied_bps: number
  attention_bps: number
  supply_wave_qty: number
  supply_injected_qty: number
  promo_campaign_id: string | null
  is_bust: boolean
  active: boolean
}

export interface CollectionPreviewItem {
  base_id: string
  name: string
  image: string
  category: string
  rarity: string
  rarity_name: string
  rarity_color: string
}

export interface CollectionCategoryBreakdown {
  category: string
  category_name: string
  count: number
}

export interface CollectionProgress {
  owned_distinct: number
  total_distinct: number
  owned_units: number
  completion_bps: number
  completed: boolean
}

export interface CollectionSummary {
  id: string
  name: string
  release_date: string | null
  item_count: number
  categories: CollectionCategoryBreakdown[]
  preview_items: CollectionPreviewItem[]
  progress: CollectionProgress | null
}

export interface CollectionAlbumProgress {
  started_count: number
  completed_count: number
  owned_distinct: number
  total_distinct: number
  owned_units: number
  completion_bps: number
}

export interface CollectionsResponse {
  items: CollectionSummary[]
  total: number
  viewer_progress: CollectionAlbumProgress | null
  revision: number
  world_time_ms: number
}

export interface CollectionItem {
  base_id: string
  name: string
  item_type: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  image: string
  owned: boolean
  owned_units: number
}

export interface CollectionDetailResponse {
  id: string
  name: string
  release_date: string | null
  item_count: number
  categories: CollectionCategoryBreakdown[]
  progress: CollectionProgress | null
  items: CollectionItem[]
  revision: number
  world_time_ms: number
}

export interface NotificationReadResponse {
  revision: number
  world_time_ms: number
  marked_read: number
  unread_count: number
}

export interface ActorDirectoryEntry {
  id: string
  name: string
  kind: string
}

export interface ActorDirectoryResponse {
  items: ActorDirectoryEntry[]
  total: number
  revision: number
  world_time_ms: number
}

export interface AgentCareerEvent {
  at_ms: number
  kind: string
  from_tier: number
  to_tier: number
  note: string
}

export interface AgentRebrandRecord {
  at_ms: number
  old_name: string
  old_slug: string
  new_name: string
  new_slug: string
}

export interface FactionView {
  id: string
  name: string
  kind: string
  motto: string
  alignment_traits: string[]
  member_ids: string[]
  archived_member_ids: string[]
  member_count: number
  active_member_count: number
  archived_member_count: number
  member_accounts: number
  leader_id: string | null
  public_volume_cents: number
  public_prints: number
  trade_count: number
  influence_bps: number
  created_at_ms: number
  updated_at_ms: number
}

export interface InterFactionFlowView {
  key: string
  faction_a: string
  faction_b: string
  faction_a_name: string
  faction_b_name: string
  volume_cents: number
  trade_count: number
  last_trade_ms: number
}

export interface NarrativeArcView {
  id: string
  season_index: number
  title: string
  theme: string
  rotation: string
  campaign: string
  leader_faction_id: string | null
  leader_faction_name: string
  summary: string
  started_at_ms: number
  updated_at_ms: number
}

export interface NarrativesResponse {
  enabled: boolean
  factions: FactionView[]
  inter_faction_flows: InterFactionFlowView[]
  arcs: NarrativeArcView[]
  legacy_entry_count: number
  revision: number
  world_time_ms: number
}

export interface LegacyHallEntryView {
  firm_id: string
  slug: string
  name: string
  archetype: string
  status: string
  career_tier: number
  reputation: number
  trust_bps: number
  public_volume_cents: number
  public_prints: number
  aliases: string[]
  parent_firm_id: string | null
  archived_at_ms: number
  obituary: string
  faction_id: string | null
  faction_name: string | null
}

export interface LegacyHallObituary {
  id: number
  firm_id: string
  firm_name: string
  archetype: string
  closed_at_ms: number
  lots_pending?: number
  note?: string
}

export interface SeasonChampionView {
  season_index: number
  season_title: string
  rotation: string
  theme: string
  division_id: string
  participant_id: string
  participant_type: string
  name: string
  points_cents: number
}

export interface MarketEventView {
  id: string
  template_id: string
  family: string
  name: string
  description: string
  outcome_event_kind: string
  linked_prediction_template: string
  target_categories: string[]
  targets: string[]
  target_names: string[]
  starts_at_ms: number
  resolves_at_ms: number
  duration_ticks: number
  demand_shock_bps: number
  supply_shock_bps: number
  attention_bps: number
  effects_applied: boolean
  status: string
  outcome_yes: boolean | null
  resolved_at_ms: number | null
  season_index: number | null
}

export interface MarketEventsResponse {
  enabled: boolean
  scheduled: MarketEventView[]
  history: MarketEventView[]
  total_scheduled: number
  total_resolved: number
  total_yes: number
  total_no: number
  effects_applied_count: number
  revision: number
  world_time_ms: number
}

export interface LegacyHallResponse {
  enabled: boolean
  entries: LegacyHallEntryView[]
  obituaries: LegacyHallObituary[]
  seasonal_arcs: NarrativeArcView[]
  season_champions?: SeasonChampionView[]
  narrative_event_history?: MarketEventView[]
  generated_at_ms: number
  revision: number
  world_time_ms: number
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

export interface PublicTitleView {
  id: string
  name: string
  description: string
  kind: string
}

export interface PublicPrintView {
  tape_id: number
  world_time_ms: number
  sku: string
  item_name: string
  qty: number
  unit_price_cents: number
  gross_cents: number
  venue: string
  side: string
  role: string
  related_ids?: string[]
}

export interface PublicProfileResponse {
  revision: number
  world_time_ms: number
  profile_id: string
  name: string
  avatar: Avatar
  difficulty: Difficulty
  created_at_ms: number
  titles: PublicTitleView[]
  achievements_count: number
  net_worth_cents: number
  realized_profit_cents: number
  login_streak_days: number
  best_login_streak_days: number
  division_id: string | null
  division_name: string | null
  office_theme: string
  office_visits: number
  showcase: Array<{
    slot_index: number
    kind: string
    id: string
    sku: string
    name: string
    category: string | null
    stickers: number
  }>
  recent_prints: PublicPrintView[]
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
  read_at_ms?: number | null
  /** Platform scope for `trade_lock_expired` notifications (`market` | `non_market` | `both`). */
  lock_scope?: string | null
}

export interface JournalEntry {
  id: number
  at_ms: number
  world_time_ms: number
  kind: string
  text: string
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

export interface NotificationsResponse {
  items: NotificationItem[]
  total: number
  limit: number
  next_cursor?: string | null
  unread_count: number
  revision: number
  world_time_ms: number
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

export interface ContactAvatarView {
  initials: string
  color: string
  accent: string
}

export interface TrustThresholdView {
  level: number
  xp_required: number
}

export interface ContactPerk {
  level: number
  id: string
  name: string
  description: string
  feature_tags: string[]
  params: Record<string, number>
  unlocked: boolean
}

export interface ContactVoice {
  tone: string
  greeting: string
}

export interface Contact {
  id: string
  name: string
  nickname: string
  role: string
  firm: string
  bio: string
  avatar: ContactAvatarView
  services: string[]
  voice: ContactVoice | null
  patron_of: string[]
  ally_of: string[]
  protected: boolean
  unlocked: boolean
  level: number
  xp: number
  next_level_xp: number | null
  trust_thresholds: TrustThresholdView[]
  perks: ContactPerk[]
  active_features: string[]
  messages_count: number
  unread_count: number
}

export interface ContactMessage {
  id: number
  at_ms: number
  world_time_ms: number
  subject: string
  body: string
  read: boolean
}

export interface EffectivePerk {
  contact: string
  contact_name: string
  perk_id: string
  name: string
  description: string
  level: number
  feature_tags: string[]
  params: Record<string, number>
}

export interface ContactDetail extends Contact {
  messages: ContactMessage[]
  effective_perks: EffectivePerk[]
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

export interface DailyRecap {
  day_index: number
  world_time_ms: number
  regime: string
  index_value_micros: number
  change_24h_bps: number
  volume_gross_cents: number
  active_events: string[]
  active_boom_kinds: string[]
  top_mover_sku: string | null
  top_mover_name?: string | null
  top_mover_change_bps: number
  headline: string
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
  daily_recaps?: DailyRecap[]
  rumors?: RumorRecord[]
  prediction_schedules?: {
    next_day_ms: number
    next_week_ms: number
    next_armory_rotation_ms: number
    next_operation_ms: number
    next_major_ms: number
    events: KnownEvent[]
  }
}

export interface OfflineFill {
  tape_id: number
  at_ms: number
  sku: string
  qty: number
  unit_price_cents: number
  gross_cents: number
  venue: string
  side: string | null
  role: string
  fee_cents: number
  big_print: boolean
}

export interface OfflineNotification {
  id: number
  at_ms: number
  world_time_ms: number
  kind: string
  title: string
  message: string
}

export interface OfflineHeadline {
  id: string
  category: string
  channel: string
  headline: string
  world_time_ms: number
  gazette_issue: number | null
}

export interface OfflineRegimePoint {
  at_ms: number
  index_value_micros: number
  change_24h_bps: number
  regime: string
}

export interface OfflineQuietLeak {
  id: string
  at_ms: number
  sku: string
  tier: string
  headline: string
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
  escrow_before?: Balances
  escrow_after?: Balances
  net_worth_before_cents: number
  net_worth_after_cents: number
  inventory_value_before_cents?: number
  inventory_value_after_cents?: number
  inventory_cost_basis_before_cents?: number
  inventory_cost_basis_after_cents?: number
  prediction_value_before_cents?: number
  prediction_value_after_cents?: number
  debt_before_cents?: number
  debt_after_cents?: number
  external_inflow_delta_cents: number
  realized_pnl_delta_cents: number
  unrealized_pnl_delta_cents: number
  fees_paid_cents: number
  fills: OfflineFill[]
  ledger_summary?: Record<string, { count: number; net_cents: number }>
  expired_offers?: string[]
  expired_wanted?: string[]
  ended_lots?: string[]
  headlines: OfflineHeadline[]
  watchlist_alerts: OfflineNotification[]
  promos: string[]
  index_history?: OfflineRegimePoint[]
  regime_changes: string[]
  gazette_issues: number[]
  armory_events: string[]
  liquidation_events: string[]
  margin_events: string[]
  quiet_leaks: OfflineQuietLeak[]
  locker_events: string[]
  notifications: OfflineNotification[]
  daily_recaps?: DailyRecap[]
  acknowledged: boolean
}

export interface OfflineReportResponse {
  revision: number
  world_time_ms: number
  report: OfflineReport | null
}

export interface StackLine {
  sku: string
  qty: number
}

export interface RumorRecord {
  id: string
  template_id: string
  topic: string
  credibility_tier: string
  credibility_bps: number
  headline: string
  body: string
  target_sku: string | null
  target_category: string | null
  status: string
  created_at_ms: number
  resolved_at_ms: number | null
}
