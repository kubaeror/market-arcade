/**
 * Hand-maintained TypeScript contracts mirroring docs/API.md (the Rust server
 * DTOs are authoritative). The browser only renders these server-computed
 * values; it never derives prices, odds, balances or outcomes.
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

export interface AgentPublicStats {
  prints: number
  volume_cents: number
  buy_cents: number
  sell_cents: number
  last_print_ms: number | null
  skus: string[]
}

export interface AgentPublicPrintView {
  tape_id: number
  world_time_ms: number
  sku: string
  item_name: string
  qty: number
  unit_price_cents: number
  gross_cents: number
  venue: string
  role: string
  counterparty_name: string
}

export interface AgentPublicProfileView {
  id: string
  slug: string
  name: string
  archetype: string
  archetype_label: string
  initials: string
  avatar_color: string
  tagline: string
  bio: string
  strategy_traits: string[]
  home_categories: string[]
  risk_profile: string
  capital_tier: number
  status: string
  is_former: boolean
  is_analyst: boolean
  joined_at_ms: number
  became_former_at_ms: number | null
  tenure_ms: number
  public_stats: AgentPublicStats
  recent_prints: AgentPublicPrintView[]
  strategy_style?: string
  risk_tolerance_bps?: number
  horizon_ticks?: number
  career_tier?: number
  promotions?: number
  demotions?: number
  reputation?: number
  trust_bps?: number
  parent_firm_id?: string | null
  lineage_root_id?: string
  aliases?: string[]
  rebrand_history?: AgentRebrandRecord[]
  career_history?: AgentCareerEvent[]
  npc_rivalries?: NpcRivalryView[]
  npc_challenges?: NpcChallengeView[]
  faction_id?: string | null
  faction_name?: string | null
  sponsorships?: SponsorContractView[]
  analyst_track_record?: AnalystTrackRecordView | null
}

export interface SponsorContractView {
  id: string
  sponsor_label: string
  recipient_label: string
  kind: string
  amount_cents: number
  payments_total: number
  payments_made: number
  total_paid_cents: number
  started_at_ms: number
  next_payment_at_ms: number
  ends_at_ms: number
  status: string
  season_index?: number | null
}

export interface SponsorStoryView {
  id: number
  contract_id: string
  kind: string
  sponsor_label: string
  recipient_label: string
  summary: string
  season_index?: number | null
  at_ms: number
}

export interface AnalystTrackRecordView {
  firm_id: string
  name: string
  issued: number
  updates: number
  evaluated: number
  correct: number
  accuracy_bps: number
  score_bps: number
  bias_bps: number
  last_evaluated_tick?: number | null
}

export interface ForecastMetricsView {
  pending: number
  tracked_firms: number
  total_issued: number
  total_updates: number
  total_evaluated: number
  total_correct: number
  aggregate_score_bps: number
  aggregate_bias_bps: number
}

export interface RumorCycleRecord {
  id: string
  rumor_id?: string | null
  analyst_id?: string | null
  template_id: string
  topic: string
  target_sku?: string | null
  credibility_bps: number
  status: string
  opened_at_ms: number
  resolves_at_ms: number
  resolved_at_ms?: number | null
  outcome_bps: number
}

export interface NegotiationView {
  id: string
  venue: string
  root_id: string
  round: number
  actor_label: string
  counterparty_label: string
  price_per_unit_cents?: number | null
  quantity?: number | null
  status: string
  created_at_ms: number
  updated_at_ms: number
}

export interface AuctionStrategyEventView {
  id: number
  lot_id: string
  actor_label: string
  archetype: string
  strategy: string
  bid_cents: number
  min_bid_cents: number
  shade_bps: number
  snipe_window: boolean
  at_ms: number
}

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

export interface RealismOverviewResponse {
  enabled: boolean
  sponsor_contracts: SponsorContractView[]
  sponsor_stories: SponsorStoryView[]
  total_sponsor_paid_cents: number
  total_external_sponsor_cents: number
  track_records: AnalystTrackRecordsView
  rumor_cycles: RumorCycleRecord[]
  negotiations: NegotiationView[]
  negotiation_rounds: number
  auction_events: AuctionStrategyEventView[]
  prediction_depth: PredictionDepthView
  revision: number
  world_time_ms: number
}

export interface AnalystTrackRecordsView {
  enabled: boolean
  records: AnalystTrackRecordView[]
  metrics: ForecastMetricsView
}

export interface AnalystTrackRecordsResponse extends AnalystTrackRecordsView {
  rumor_cycles: RumorCycleRecord[]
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

export interface NpcChallengeView {
  id: string
  key: string
  firm_a: string
  firm_b: string
  firm_a_name: string
  firm_b_name: string
  challenger: string
  challenged: string
  challenger_name: string
  challenged_name: string
  kind: string
  status: string
  target_bps: number
  challenger_value_bps: number
  challenged_value_bps: number
  created_at_ms: number
  resolved_at_ms: number | null
  updated_at_ms: number
  resolution: string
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

export interface AgentPublicProfileResponse extends AgentPublicProfileView {
  revision: number
  world_time_ms: number
}

export interface AgentDirectoryResponse {
  items: AgentPublicProfileView[]
  total: number
  limit: number
  next_cursor: string | null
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

export interface NotificationsResponse {
  items: NotificationItem[]
  total: number
  limit: number
  next_cursor?: string | null
  unread_count: number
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

export interface AppliedSticker {
  slot: number
  sticker_sku: string
  applied_at_ms: number
  cost_basis_cents: number
}

export interface StickerPreview {
  slot: number
  sticker_sku: string
  name: string
  image: string
  value_cents?: number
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
  /** Floatless unique SKU (suppress false 0.0000 floats/badges/percentiles). */
  floatless?: boolean
  min_float_micro?: number | null
  max_float_micro?: number | null
  float_percentile_bps?: number | null
  float_tier?: string | null
  float_badges?: string[]
  wear: string | null
  wear_name: string | null
  edition: string | null
  pattern_label: string | null
  pattern_tier: string | null
  stickers: AppliedSticker[]
  sticker_previews?: StickerPreview[]
  /** Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for knives/gloves/agents and stacks). */
  sticker_slots?: number
  /** Remaining legal sticker slots. */
  sticker_slots_free?: number
  locked: boolean
  /** Stored lock platform scope (`market` | `non_market` | `both`; `both` is the neutral default). */
  lock_scope?: string | null
  /** Active lock for Market actions (authoritative per-platform flag). */
  locked_market?: boolean
  /** Active lock for Platform 2 (Vault/Trade) actions (authoritative per-platform flag). */
  locked_non_market?: boolean
  lock_kind: string | null
  unlock_at_ms: number | null
  escrow_order_id: string | null
  status: 'available' | 'locked' | 'listed' | string
  cost_basis_cents: number
  unit_cost_cents: number
  value_cents: number
  unit_value_cents: number
  pnl_cents: number
  acquired_at_ms: number
  source: string
  locker_id: string | null
  effective_locker_id: string | null
  tags: string[]
  provenance_eligible: boolean
  certificate?: Certificate | null
  provenance_premium_bps?: number
  item_type?: string
  container_type?: string | null
  is_container?: boolean
  container_key_sku?: string | null
  container_key_name?: string | null
  container_keys_owned?: number | null
  container_opens_available?: number | null
  container_ev_per_open_cents?: number | null
  promo_purchase?: boolean
  /** Effective server buyback quote in cents (`null` when Vault is not buying). */
  buyback_cents?: number | null
  tradable?: boolean
}

export interface InventoryLockerSummary {
  id: string
  name: string
  icon: string
  color: string
  is_main: boolean
  instance_count: number
  stack_count: number
  total_units: number
  total_value_cents: number
}

export interface InventoryGroup {
  key: string
  label: string
  items: InventoryItem[]
  total_units: number
  total_value_cents: number
  total_pnl_cents: number
}

export interface AutoFileConditions {
  category?: string | null
  container_type?: string | null
  rarity?: string | null
  collection?: string | null
  min_value_cents?: number | null
  tag?: string | null
  source?: string | null
  armory?: boolean | null
}

export interface AutoFileRule {
  id: string
  name?: string | null
  enabled: boolean
  locker_id: string
  conditions: AutoFileConditions
}

export interface AutoFileRuleInput {
  name?: string | null
  enabled?: boolean
  locker_id: string
  conditions: AutoFileConditions
}

export interface AutoFileRuleUpdate {
  name?: string | null
  enabled?: boolean
  locker_id?: string
  conditions?: AutoFileConditions
}

export interface AutoFileMove {
  kind: string
  item_id: string
  sku: string
  from_locker_id: string | null
  to_locker_id: string
  rule_id: string
}

export interface ApplyRulesResponse {
  revision: number
  world_time_ms: number
  dry_run: boolean
  moves: AutoFileMove[]
  moved_instances: number
  moved_stacks: number
}

export interface InventoryResponse {
  items: InventoryItem[]
  groups?: InventoryGroup[]
  total: number
  instance_count?: number
  stack_count?: number
  total_units?: number
  total_value_cents?: number
  total_cost_basis_cents?: number
  total_pnl_cents?: number
  lockers?: InventoryLockerSummary[]
  main_locker_id?: string | null
  group_by?: string
  sort?: string
  sort_dir?: string
  auto_file_rules?: AutoFileRule[]
  revision: number
  world_time_ms: number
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

// ---------------------------------------------------------------------------
// VAULT730 storefront, checkout, buyback and intake (Task 6 API)
// ---------------------------------------------------------------------------

export type IntakeState = 'open' | 'limited' | 'full' | 'reopening'
export type VaultSort =
  | 'name'
  | 'price_asc'
  | 'price_desc'
  | 'discount'
  | 'demand'
  | 'stock'
  | 'buyback'
  | 'promo'
  | 'below_steam'
  | 'price_to_steam_asc'

export interface PromoView {
  id: string
  kind: string
  sku: string
  discount_bps: number
  qty_limit: number
  qty_sold: number
  remaining_qty: number
  start_at_ms: number
  end_at_ms: number
  active: boolean
  /** Effective units purchasable at the promo price at the evaluated time; null when inactive. */
  promo_available_units?: number | null
  campaign_id?: string | null
  campaign_kind?: string | null
}

export interface CampaignFilterView {
  categories: string[]
  category: string | null
  collection: string | null
  promo_only: boolean
  max_price_cents: number | null
  sort: string
}

export interface CampaignCtaView {
  label: string
  link: string
  filter: CampaignFilterView
}

export interface CampaignDiscountView {
  min_bps: number
  max_bps: number
  actual_bps: number
}

export interface CampaignItemView {
  sku: string
  base_id: string
  name: string
  base_name: string
  image: string
  category: string
  rarity: string
  collection: string | null
  stackable: boolean
  reference_price_cents: number
  fvm_cents: number
  price_cents: number
  sale_price_cents: number
  discount_bps: number
  promo_id: string | null
  promo_discount_bps: number | null
  stock_units: number
  promo_remaining: number
  promo_available_units?: number
  promo_qty_limit?: number
  tradable?: boolean
}

export interface PromoCampaignView {
  id: string
  template_id: string
  kind: string
  state: string
  title: string
  subtitle: string
  eyebrow: string
  badge: string
  cta: CampaignCtaView
  discount_bps: CampaignDiscountView
  starts_at_ms: number
  ends_at_ms: number
  countdown_ms: number
  theme: string
  accent: string
  gradient: string
  banner_art: string
  category: string | null
  collection: string | null
  categories: string[]
  collections: string[]
  stock_total: number
  stock_left: number
  promo_available_units?: number
  featured_skus: string[]
  items: CampaignItemView[]
  boom_kinds: string[]
}

export interface CampaignsResponse {
  active: PromoCampaignView[]
  upcoming: PromoCampaignView[]
  items: PromoCampaignView[]
  total: number
  active_boom_kinds: string[]
  active_booms: BoomView[]
  revision: number
  world_time_ms: number
}

export interface DealSectionView {
  id: string
  title: string
  subtitle: string
  badge: string
  kind: string
  theme: string
  accent: string
  gradient: string
  campaign_id: string | null
  cta: CampaignCtaView
  items: CampaignItemView[]
  total: number
}

export interface DealsResponse {
  sections: DealSectionView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface VaultItemSummary {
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
  /** Floatless unique SKU (no authored float bounds; suppress false 0.0000 floats). */
  floatless: boolean
  /** Stackables and floatless uniques accept SKU + quantity checkout lines. */
  bulk_purchasable: boolean
  image: string
  liquidity_tier: string
  tags: string[]
  provenance_class: string
  provenance_eligible: boolean
  reference_price_cents: number
  fvm_cents: number
  sale_cents: number
  buyback_cents: number | null
  buyback_available: boolean
  stock_units: number
  soft_cap_units: number
  hard_cap_units: number
  target_units_micro: number
  stock_health_bps: number
  days_of_supply: number
  intake_state: IntakeState | string
  category_state: IntakeState | string
  demand_score_bps: number
  demand_label: string
  promo: PromoView | null
  promo_available_units?: number | null
  /** Additive offer-book summary (multi-offer ask range/count/depth; future T36). */
  offer_count?: number | null
  ask_min_cents?: number | null
  ask_max_cents?: number | null
  offer_depth_units?: number | null
  discount_vs_reference_bps: number
  preview_float_micro?: number | null
  preview_float_percentile_bps?: number | null
  preview_float_tier?: string | null
  preview_float_badges?: string[]
  preview_wear?: string | null
  preview_edition?: string | null
  preview_stickers?: StickerPreview[]
  delivery_lock_ms?: number
  promo_purchase?: boolean
  tradable?: boolean
}

export interface VaultItemsResponse {
  items: VaultItemSummary[]
  total: number
  page: number
  per_page: number
  total_pages: number
  next_cursor?: string | null
  revision: number
  world_time_ms: number
}

export interface VaultVariantSummary {
  sku: string
  name: string
  wear: string | null
  edition: string | null
  image: string
  sale_cents: number
  buyback_cents: number | null
  stock_units: number
  intake_state: IntakeState | string
}

export interface VaultInstanceSummary {
  id: string
  /** `null` for floatless unique instances (never render a false 0.0000 float). */
  float_micro: number | null
  /** Whether the SKU is a floatless unique variant. */
  floatless?: boolean
  min_float_micro?: number | null
  max_float_micro?: number | null
  float_percentile_bps?: number | null
  float_tier?: string | null
  float_badges?: string[]
  wear: string | null
  edition: string | null
  pattern_seed: number | null
  pattern_label: string | null
  pattern_tier: string | null
  stickers: AppliedSticker[]
  /** Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for knives/gloves/agents). */
  sticker_slots?: number
  /** Remaining legal sticker slots. */
  sticker_slots_free?: number
  /** Display previews of applied stickers on this instance (server-resolved names/images). */
  sticker_previews?: StickerPreview[]
  provenance: InstanceProvenance
  sale_cents: number
  buyback_cents: number | null
  promo_id: string | null
  /** Deterministic u32 offer id for selection/validation. */
  offer_id?: number
  /** Slot/level id (u32, supports slots above 255). */
  slot_id?: number
  /** 1-based ask level index best-first. */
  level?: number
  /** Unit price in cents (same as sale_cents). */
  price_cents?: number
  /** Executable quantity at this offer (1 for unique instances). */
  available_qty?: number
  owner_actor_id?: string
  owner_label?: string
  source?: string
  executable?: boolean
  generation?: number
  revision?: number
  issued_tick?: number
  expires_tick?: number
  ttl_ticks?: number
  expires_at_ms?: number
}

export interface VaultOfferSummary {
  offer_id: number
  slot_id: number
  level: number
  price_cents: number
  available_qty: number
  owner_actor_id: string
  owner_label: string
  source: string
  executable: boolean
  generation: number
  revision: number
  issued_tick: number
  expires_tick: number
  ttl_ticks: number
  expires_at_ms: number
  kind: 'instance' | 'stack_level' | string
  instance_id?: string | null
  float_micro?: number | null
  floatless: boolean
  wear: string | null
  edition: string | null
  pattern_seed?: number | null
  pattern_label?: string | null
  pattern_tier?: string | null
  promo_id?: string | null
}

export interface VaultOfferLevel {
  level: number
  price_cents: number
  qty: number
  cumulative_qty: number
  offer_id: number
  owner_actor_id: string
  owner_label: string
  source: string
  executable: boolean
  generation: number
  revision: number
  issued_tick: number
  expires_tick: number
  ttl_ticks: number
  expires_at_ms: number
  promo_id?: string | null
}

export interface VaultSkuQuote {
  sku: string
  stackable: boolean
  stock_units: number
  target_units_micro: number
  soft_cap_units: number
  hard_cap_units: number
  stock_health_bps: number
  days_of_supply: number
  demand_score_bps: number
  intake_state: IntakeState | string
  category: string
  category_state: IntakeState | string
  promo: PromoView | null
  promo_available_units?: number | null
  sale_cents: number
  buyback_cents: number | null
  normal_buyback_cents: number | null
  buyback_suspended: boolean
  tier_multiplier_bps: number
  reserve_multiplier_bps: number
  buyback_margin_bps: number
  min_buyback_margin_bps: number
}

export interface QuotaSummary {
  used_units: number
  used_value_cents: number
  used_sku_units: Record<string, number>
  limit_units: number
  limit_value_cents: number
  per_sku_limit_units: number
  mina_bonus_bps: number
  window_ms: number
  reset_at_ms: number | null
}

export interface VaultPricePoint {
  at_ms: number
  sale_cents: number
  buyback_cents: number | null
  fvm_cents: number
  promo_id?: string | null
}

export interface VaultItemDetail extends VaultItemSummary {
  description: string | null
  variants: VaultVariantSummary[]
  instances: VaultInstanceSummary[]
  quote: VaultSkuQuote
  quota: QuotaSummary | null
  history: VaultPricePoint[]
  recent_trades: TapeEntry[]
  offers?: VaultOfferSummary[]
  offers_truncated?: boolean
  ask_levels?: VaultOfferLevel[]
  bid_levels?: VaultOfferLevel[]
  offer_generation?: number
  offer_revision?: number
  offer_issued_tick?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
  buyback_depth_units?: number
  revision: number
  world_time_ms: number
}

export interface VaultCategorySummary {
  category: string
  name: string
  units: number
  max_units: number
  fvm_cents: number
  max_fvm_cents: number
  capital_share_bps: number
  max_share_house_bps: number
  at_cap: boolean
  near_cap: boolean
  state: IntakeState | string
}

export interface VaultIntakeSkuSummary {
  sku: string
  category: string
  stock_units: number
  target_units_micro: number
  soft_cap_units: number
  hard_cap_units: number
  intake_state: IntakeState | string
  category_state: IntakeState | string
  demand_score_bps: number
  demand_label: string
  days_of_supply: number
}

export interface VaultIntakeResponse {
  categories: VaultCategorySummary[]
  items: VaultIntakeSkuSummary[]
  total: number
  page: number
  per_page: number
  total_pages: number
  user_quota: QuotaSummary | null
  quota_reset_at_ms: number | null
  window_ms: number
  revision: number
  world_time_ms: number
}

export interface VaultPromosResponse {
  items: PromoView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface CheckoutLineRequest {
  instance_id?: string | null
  sku?: string | null
  qty?: number | null
  expected_unit_price_cents?: number | null
  offer_id?: number | null
  offer_ids?: number[] | null
  expected_generation?: number | null
  max_price_cents?: number | null
}

export interface CheckoutRequest {
  items: CheckoutLineRequest[]
  expected_total_cents?: number | null
  accept_changed?: boolean
  offer_generation?: number | null
  max_slippage_bps?: number | null
}

export interface CheckoutLineView {
  index: number
  /** `instance`, `stack`, or `bulk` (floatless unique SKU + qty). */
  kind: 'instance' | 'stack' | 'bulk' | string
  instance_id: string | null
  sku: string
  qty: number
  unit_price_cents: number
  promo_id: string | null
  promo_discount_bps: number | null
  promo_available_units?: number | null
  promo_qty_limit?: number | null
  available: number
  valid: boolean
  line_total_cents: number
  reason: string | null
  selected_offer_ids?: number[]
  offer_generation?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  weighted_average_price_cents?: number
  slippage_bps?: number
  offer_source?: string
}

export interface CheckoutChange {
  index: number
  sku: string
  display_name?: string | null
  instance_id: string | null
  expected_unit_price_cents: number | null
  current_unit_price_cents: number
  available: number
  reason: string
  message: string
}

export interface CheckoutPreviewResponse {
  revision: number
  world_time_ms: number
  lines: CheckoutLineView[]
  changed_lines: CheckoutChange[]
  total_cents: number
  expected_total_cents: number | null
  total_changed: boolean
  all_available: boolean
  balance_cents: number
  sufficient: boolean
  shortfall_cents: number
  item_count: number
  requires_confirmation: boolean
  offer_generation?: number
  offer_revision?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
  max_slippage_bps?: number | null
}

export interface CheckoutStackResult {
  stack_id: string
  sku: string
  qty: number
  unit_price_cents: number
  total_cents: number
}

export interface CheckoutResultResponse {
  revision: number
  world_time_ms: number
  purchased_instances: string[]
  purchased_stacks: CheckoutStackResult[]
  total_cents: number
  balance_before_cents?: number
  balance_after_cents: number
  ledger_entry_id: number
  lock_until_ms: number
  item_count: number
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  purchased_offer_ids?: number[]
  counterparty_actor_id?: string | null
  counterparty_source?: string | null
  offer_owner_actor_id?: string | null
  offer_owner_label?: string | null
  offer_source?: string | null
}

export interface BuybackLineRequest {
  instance_id?: string | null
  sku?: string | null
  qty?: number | null
  offer_id?: number | null
  expected_generation?: number | null
  min_price_cents?: number | null
}

export interface BuybackRequest {
  items: BuybackLineRequest[]
}

export interface BuybackLineQuote {
  index: number
  kind: string
  instance_id: string | null
  sku: string
  display_name?: string | null
  qty: number
  unit_price_cents: number
  line_total_cents: number
  retail_sale_cents: number
  intake_state: IntakeState | string
  category_state: IntakeState | string
  selected_offer_id?: number | null
  offer_generation?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
}

export interface BuybackPreviewResponse {
  revision: number
  world_time_ms: number
  lines: BuybackLineQuote[]
  total_cents: number
  item_count: number
  quota: QuotaSummary
  reserve_cents: number
  reserve_after_cents: number
  balance_cents: number
  quota_reset_at_ms: number | null
  offer_generation?: number
  offer_revision?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
  bid_depth_units?: number
}

export interface BuybackStackSold {
  sku: string
  qty: number
  unit_price_cents: number
  total_cents: number
}

export interface BuybackResultResponse {
  revision: number
  world_time_ms: number
  sold_instances: string[]
  sold_stacks: BuybackStackSold[]
  total_cents: number
  balance_before_cents?: number
  balance_after_cents: number
  reserve_after_cents: number
  ledger_entry_id: number
  quota: QuotaSummary
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  sold_offer_ids?: number[]
  counterparty_actor_id?: string | null
  counterparty_source?: string | null
  offer_owner_actor_id?: string | null
  offer_owner_label?: string | null
  offer_source?: string | null
}

// ---------------------------------------------------------------------------
// Lockers, moves and auto-file rule mutations
// ---------------------------------------------------------------------------

export interface LockerMutationResponse {
  revision: number
  world_time_ms: number
  locker: Locker
  lockers: Locker[]
  auto_file_rules: AutoFileRule[]
}

export interface LockerDeleteResponse {
  revision: number
  world_time_ms: number
  locker_id: string
  moved_instances: number
  moved_stacks: number
  disabled_rules: number
  lockers: Locker[]
  auto_file_rules: AutoFileRule[]
}

export interface MoveInventoryRequest {
  instance_ids?: string[]
  stacks?: Array<{ stack_id: string; qty?: number | null }>
  locker_id?: string | null
}

export interface MoveInventoryResponse {
  revision: number
  world_time_ms: number
  moved_instances: string[]
  moved_stacks: string[]
  locker_id: string | null
  moved_stack_units: number
}

export interface RulesResponse {
  revision: number
  world_time_ms: number
  rules: AutoFileRule[]
  total: number
  rule?: AutoFileRule | null
}

// ---------------------------------------------------------------------------
// Container Bay, Trade-Up, sticker craft, pedigree and certification
// ---------------------------------------------------------------------------

export interface ContainerOpenRequest {
  sku: string
  qty?: number | null
  all_possible?: boolean | null
}

export interface ContainerOddsEntry {
  target_sku: string
  base_id: string
  target_name?: string
  target_image?: string
  rarity: string
  group: string
  probability_bps: number
  is_rare_special: boolean
  stat_trak_chance_bps: number
  stat_trak_sku: string | null
  estimated_value_cents: number
  estimated_stat_trak_value_cents: number | null
}

export interface ContainerPreviewResponse {
  revision: number
  world_time_ms: number
  container_id: string
  sku: string
  name: string
  kind: string
  requires_key: boolean
  key_sku: string | null
  key_name: string | null
  container_qty: number
  key_qty: number
  max_opens: number
  possible_opens: number
  requested_qty: number
  can_open: boolean
  reason: string | null
  max_bulk_open: number
  ev_per_open_cents: number
  ev_total_cents: number
  odds: ContainerOddsEntry[]
  lock_ms: number
  lock_scope?: string | null
  big_pull_threshold_cents: number
}

export interface ContainerOutcome {
  sku: string
  base_id: string
  display_name?: string
  image?: string
  rarity: string
  group: string
  is_rare_special: boolean
  instance_id: string | null
  stack_id: string | null
  float_micro: number | null
  min_float_micro?: number | null
  max_float_micro?: number | null
  float_percentile_bps?: number | null
  float_tier?: string | null
  float_badges?: string[]
  wear: string | null
  edition: string | null
  pattern_seed: number | null
  pattern_label: string | null
  stat_trak: boolean
  estimated_value_cents: number
  cost_basis_cents: number
  big_pull: boolean
}

export interface ContainerOpenResultResponse {
  revision: number
  world_time_ms: number
  sku: string
  opened_qty: number
  consumed_containers: number
  consumed_keys: number
  key_sku: string | null
  results: ContainerOutcome[]
  total_estimated_value_cents: number
  best_value_cents: number
  big_pulls: number
  lock_until_ms: number
  lock_scope?: string | null
  message: string
}

export interface TradeUpRequest {
  instance_ids: string[]
}

export interface CollectionShare {
  collection: string | null
  inputs: number
  probability_bps: number
  eligible_outputs: number
}

export interface PossibleOutput {
  base_id: string
  name: string
  sku: string
  rarity: string
  wear: string
  edition: string
  float_micro: number
  probability_bps: number
  estimated_value_cents: number
}

export interface TradeUpPreviewResponse {
  revision: number
  world_time_ms: number
  instance_ids: string[]
  input_skus: string[]
  rarity: string
  contract_kind: 'standard' | 'covert' | string
  output_rarity: string
  edition: string
  stat_trak: boolean
  required_inputs: number
  input_cost_basis_cents: number
  normalized_float_avg_micro: number
  lock_ms: number
  collections: CollectionShare[]
  possible_outputs: PossibleOutput[]
  ev_cents: number
}

export interface TradeUpResultResponse {
  revision: number
  world_time_ms: number
  consumed_instance_ids: string[]
  collection: string | null
  output_instance_id: string
  output_sku: string
  output_base_id: string
  output_rarity: string
  float_micro: number
  wear: string
  edition: string
  pattern_seed: number
  pattern_label: string | null
  cost_basis_cents: number
  estimated_value_cents: number
  lock_until_ms: number
  normalized_float_avg_micro: number
  message: string
}

export interface StickerLineRequest {
  sku: string
  qty: number
}

export interface StickerCraftRequest {
  stickers: StickerLineRequest[]
}

export interface StickerPlanItem {
  slot: number
  sticker_sku: string
  cost_basis_cents: number
}

export interface StickerCraftPreviewResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  slots_total: number
  slots_used: number
  slots_free: number
  requested_qty: number
  planned: StickerPlanItem[]
  sticker_cost_basis_cents: number
  current_basis_cents: number
  new_basis_cents: number
  current_value_cents: number
  new_value_cents: number
  sticker_uplift_cents: number
  sticker_premium_bps: number
}

export interface StickerCraftResultResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  applied: AppliedSticker[]
  applied_qty: number
  sticker_cost_basis_cents: number
  cost_basis_cents: number
  slots_used: number
  value_cents: number
  sticker_uplift_cents: number
  message: string
}

export interface StickerScrapeRequest {
  slot: number
}

export interface StickerScrapeResultResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  removed: AppliedSticker
  slots_used: number
  cost_basis_cents: number
  value_cents: number
  sticker_uplift_cents: number
  message: string
}

export type CertificateTier = 'verified' | 'choice' | 'masterwork'

export interface Certificate {
  id: string
  tier: CertificateTier | string
  score: number
  certified_at_ms: number
  premium_bps: number
}

export interface InstanceProvenance {
  eligible: boolean
  activated_at_ms: number | null
  backfilled: boolean
  certificate: Certificate | null
  featured: boolean
  entries: PedigreeEntry[]
}

export interface PedigreeEntry {
  seq: number
  at_ms: number
  kind: string
  venue: string | null
  price_cents: number | null
  owner_id: string
  buyer_id: string | null
  seller_id: string | null
  container_sku: string | null
  big_pull: boolean
  note: string
}

export interface PedigreeViewResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  eligible: boolean
  activated_at_ms: number | null
  certificate: Certificate | null
  featured: boolean
  premium_bps: number
  entries: PedigreeEntry[]
}

export interface CertificationPreviewResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  fvm_cents: number
  eligible: boolean
  already_certified: boolean
  contact_unlocked: boolean
  trust_level: number
  required_trust: number
  tier: CertificateTier | string
  tier_label: string
  score: number
  premium_bps: number
  fee_cents: number
  fee_flat_cents: number
  fee_percent_cents: number
  fee_min_cents: number
  daily_used: number
  daily_limit: number
  can_certify: boolean
  reason: string | null
  vault_balance_cents: number
}

export interface CertificationResultResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  certificate: Certificate
  fee_cents: number
  vault_balance_cents: number
  pedigree_entries: number
  sku_attribute_premium_bps: number
  message: string
}


/* -------------------------------------------------------------------------- */
/* Task 15 — Exchange, Wanted, Quiet Desk, Lot House                         */
/* -------------------------------------------------------------------------- */

export interface StackLine {
  sku: string
  qty: number
}

export type PartnerModel =
  | 'trade_desk'
  | 'collector'
  | 'flipper'
  | 'sniper'
  | 'whale'
  | 'fair_value'
  | 'generic'
  | 'profile'

export interface PartnerRef {
  id: string
  actor_id: string
  kind: string
  model: PartnerModel
  contact: string | null
  profile_id: string | null
  unlocked: boolean
}

export interface PartnerInfo extends PartnerRef {
  name: string
  margin_bps: number
  counter_max_shortfall_bps: number
  vault_balance_cents: number
  inventory_positions: number
}

export interface ExchangePartnersResponse {
  items: PartnerInfo[]
  total: number
  revision: number
  world_time_ms: number
}

export interface PartnerInventoryItem {
  kind: 'instance' | 'stack' | string
  instance_id: string | null
  sku: string
  qty: number
  float_micro: number | null
  wear: string | null
  edition: string | null
  pattern_tier: string | null
  sticker_count: number
  sticker_slots?: number
  sticker_slots_free?: number
  fvm_cents: number
  partner_value_cents: number
  name?: string
  base_name?: string
  image?: string
  category?: string
  category_name?: string
  rarity?: string
  rarity_name?: string
  rarity_color?: string
  collection?: string | null
  collection_name?: string | null
  wear_name?: string | null
  stickers?: StickerPreview[]
  reference_price_cents?: number
  discount_vs_reference_bps?: number
  unlock_at_ms?: number | null
  lock_scope?: string | null
  locked_market?: boolean
  locked_non_market?: boolean
  lock_kind?: string | null
}

export type TradeSort =
  | 'default'
  | 'below_steam'
  | 'price_to_steam_asc'
  | 'price_asc'
  | 'price_desc'
  | 'float_asc'
  | 'float_desc'
  | 'stickers_desc'
  | 'ending_soon'

export interface TradeInventoryItem {
  kind: 'instance' | 'stack' | string
  instance_id: string | null
  base_id: string
  sku: string
  qty: number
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
  wear: string | null
  wear_name: string | null
  edition: string | null
  pattern_tier: string | null
  pattern_label?: string | null
  pattern_seed?: number | null
  float_micro: number | null
  /** Floatless unique SKU (suppress false 0.0000 floats). */
  floatless?: boolean
  stickers: StickerPreview[]
  sticker_count: number
  /** Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for knives/gloves/agents and stacks). */
  sticker_slots?: number
  /** Remaining legal sticker slots. */
  sticker_slots_free?: number
  fvm_cents: number
  reference_price_cents: number
  partner_value_cents: number
  discount_vs_reference_bps: number
  below_steam: boolean
  unlock_at_ms: number | null
  /** Legacy Platform 2 (NonMarket) trade-lock flag; use per-platform flags for UI. */
  locked: boolean
  lock_scope?: string | null
  locked_market?: boolean
  locked_non_market?: boolean
  lock_kind?: string | null
}

export interface TradeFacetCount {
  id: string
  name: string
  count: number
}

export interface TradeFacets {
  categories: TradeFacetCount[]
  wears: TradeFacetCount[]
  editions: TradeFacetCount[]
  rarities: TradeFacetCount[]
  collections: TradeFacetCount[]
  pattern_tiers: TradeFacetCount[]
  below_steam_count: number
}

export interface TradeItemsResponse {
  partner: PartnerInfo
  items: TradeInventoryItem[]
  total: number
  limit?: number
  page: number
  per_page: number
  total_pages: number
  next_cursor?: string | null
  facets: TradeFacets
  revision: number
  world_time_ms: number
}

export interface TradeSuggestRequest {
  partner?: string
  give_instances: string[]
  give_stacks: StackLine[]
  budget_cents?: number
  include_topup?: boolean
  limit?: number
}

export interface TradeSuggestion {
  kind: string
  receive_instances: string[]
  receive_stacks: StackLine[]
  receive_lines: ExchangeLineQuote[]
  receive_items: TradeInventoryItem[]
  partner_value_cents: number
  give_value_cents: number
  commission_cents: number
  profile_topup_cents: number
  profile_required_vault_cents: number
  vault_balance_after_cents: number
  decision: PartnerDecision
  fit_bps: number
  score: number
  topup_needed: boolean
}

export interface TradeSuggestResponse {
  revision: number
  world_time_ms: number
  partner: PartnerRef
  give_value_cents: number
  commission_bps: number
  vault_balance_cents: number
  topup_budget_cents: number
  total_budget_cents: number
  include_topup: boolean
  suggestions: TradeSuggestion[]
  upgrade_targets: TradeSuggestion[]
}

export interface TradeSelectBudgetRequest {
  partner?: string
  side?: 'receive' | 'give'
  budget_cents?: number
  max_per_category?: number
  categories?: string[]
  qty?: number
}

export interface TradeSelectBudgetResponse {
  revision: number
  world_time_ms: number
  partner: PartnerRef
  side: string
  selected_instances: string[]
  selected_stacks: StackLine[]
  selected_items: TradeInventoryItem[]
  total_value_cents: number
  selected_units: number
  budget_cents: number
  max_per_category: number
  per_category: Record<string, number>
}

export interface TradeFavoritesResponse {
  revision: number
  world_time_ms: number
  items: string[]
  total: number
  sku?: string | null
  favorite?: boolean | null
}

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

export interface PartnerDetailResponse {
  partner: PartnerInfo
  inventory: PartnerInventoryItem[]
  revision: number
  world_time_ms: number
}

export interface ExchangeOfferRequest {
  partner_id: string
  give_instances: string[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_stacks: StackLine[]
  profile_topup_cents: number
  partner_topup_cents: number
  message: string
}

export type PartnerDecision = 'accept' | 'counter' | 'decline' | 'manual'

export interface ExchangeLineQuote {
  side: 'give' | 'receive' | string
  instance_id: string | null
  sku: string
  display_name?: string | null
  qty: number
  fvm_cents: number
  partner_value_cents: number
}

export interface ExchangePreview {
  partner: PartnerRef
  give_lines: ExchangeLineQuote[]
  receive_lines: ExchangeLineQuote[]
  profile_gives_value_cents: number
  partner_gives_value_cents: number
  commission_bps: number
  commission_cents: number
  profile_topup_cents: number
  partner_topup_cents: number
  profile_required_vault_cents: number
  partner_required_vault_cents: number
  profile_vault_balance_cents: number
  partner_vault_balance_cents: number
  profile_can_afford: boolean
  partner_can_afford: boolean
  items_valid: boolean
  decision: PartnerDecision
  counter_profile_topup_cents: number | null
  reason: string | null
  /** Resolved public counterparty label and balance change if accepted (additive). */
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  expires_at_ms: number
}

export interface ExchangeSettlement {
  offer_id: string
  given_value_cents: number
  partner_gives_value_cents: number
  commission_cents: number
  profile_topup_cents: number
  partner_topup_cents: number
  realized_pnl_cents: number
  cash_income_cents: number
  received_cost_basis_cents: number
  tape_ids: number[]
  ledger_ids: number[]
  profile_label?: string | null
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  settled_at_ms: number
}

export type ExchangeOfferStatus =
  | 'pending'
  | 'accepted'
  | 'countered'
  | 'declined'
  | 'cancelled'
  | 'expired'

export interface OfferInstanceSummary {
  instance_id: string
  sku: string
  display_name?: string | null
  image?: string | null
  rarity?: string | null
  rarity_name?: string | null
  rarity_color?: string | null
  float_micro?: number | null
  wear?: string | null
  edition?: string | null
  pattern_tier?: string | null
  pattern_label?: string | null
}

export interface ExchangeOffer {
  id: string
  profile_id: string
  partner_id: string
  partner_actor: string
  model: PartnerModel
  initiator: 'profile' | 'partner'
  status: ExchangeOfferStatus
  profile_gives_instances: string[]
  profile_gives_stacks: StackLine[]
  profile_receives_instances: string[]
  profile_receives_stacks: StackLine[]
  profile_topup_cents: number
  partner_topup_cents: number
  commission_bps: number
  commission_cents: number
  profile_gives_value_cents: number
  partner_gives_value_cents: number
  message: string
  decline_reason: string | null
  counter_profile_topup_cents: number | null
  counter_of: string | null
  created_at_ms: number
  expires_at_ms: number
  settlement: ExchangeSettlement | null
  /** Resolved partner/profile unique-instance summaries for offer tiles. */
  instance_details?: OfferInstanceSummary[]
}

export interface ExchangeOffersResponse {
  items: ExchangeOffer[]
  total: number
  revision: number
  world_time_ms: number
}

// ---------------------------------------------------------------------------
// VAULT730 Shop trade mode (Phase D1 backend contract)
// ---------------------------------------------------------------------------

export type ShopSort =
  | 'name_asc'
  | 'name_desc'
  | 'price_asc'
  | 'price_desc'
  | 'discount_desc'

export interface ShopFacetCount {
  id: string
  name: string
  count: number
}

export interface ShopFacets {
  categories: ShopFacetCount[]
  rarities: ShopFacetCount[]
  collections: ShopFacetCount[]
  wears: ShopFacetCount[]
  editions: ShopFacetCount[]
}

export interface ShopCatalogItem {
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
  collection?: string | null
  collection_name?: string | null
  wear?: string | null
  wear_name?: string | null
  edition?: string | null
  edition_name?: string | null
  stackable: boolean
  /** Floatless unique SKU (no authored float bounds; suppress false 0.0000 floats). */
  floatless: boolean
  /** Stackables and floatless uniques accept SKU + quantity purchase lines. */
  bulk_purchasable: boolean
  kind: string
  reference_price_cents: number
  fvm_cents: number
  normal_sale_cents: number
  sale_cents: number
  discount_vs_reference_bps: number
  promo_savings_cents: number
  promo?: PromoView | null
  promo_id?: string | null
  promo_discount_bps?: number | null
  promo_end_at_ms?: number | null
  promo_ends_in_ms?: number | null
  promo_remaining_qty?: number | null
  promo_qty_limit?: number | null
  promo_available_units?: number | null
  stock_units: number
  purchasable_stock_units: number
  effective_available_units: number
  in_stock: boolean
  delivery_lock_ms: number
  tradable: boolean
}

export interface ShopCatalogResponse {
  items: ShopCatalogItem[]
  total: number
  limit?: number
  page: number
  per_page: number
  total_pages: number
  next_cursor?: string | null
  facets: ShopFacets
  revision: number
  world_time_ms: number
}

export interface ShopGiveStackLine {
  sku: string
  qty: number
}

export interface ShopReceiveItemRequest {
  instance_id?: string
  sku?: string
  qty?: number
  expected_unit_price_cents?: number
}

/** Request body for `POST /api/exchange/shop/preview` and `/execute`. */
export interface ShopTradeRequest {
  give_instances: string[]
  give_stacks: ShopGiveStackLine[]
  receive_items: ShopReceiveItemRequest[]
  expected_give_value_cents?: number
  expected_receive_value_cents?: number
  expected_topup_cents?: number
}

export interface ShopGiveLineView {
  index: number
  kind: 'instance' | 'stack' | string
  instance_id?: string | null
  sku: string
  qty: number
  unit_fvm_cents: number
  unit_value_cents: number
  line_value_cents: number
  promo_purchase: boolean
  promo_guard_cap_cents?: number | null
}

export interface ShopReceiveLineView {
  index: number
  /** `instance`, `stack`, or `bulk` (floatless unique SKU + qty). */
  kind: 'instance' | 'stack' | 'bulk' | string
  instance_id?: string | null
  sku: string
  qty: number
  valid: boolean
  reason?: string | null
  available: number
  stock_units: number
  normal_unit_price_cents: number
  unit_price_cents: number
  promo_savings_cents: number
  line_total_cents: number
  promo?: PromoView | null
  promo_id?: string | null
  promo_discount_bps?: number | null
  promo_end_at_ms?: number | null
  promo_remaining_qty?: number | null
  promo_qty_limit?: number | null
  promo_available_units?: number | null
}

export interface ShopTradeIssue {
  code: string
  message: string
  sku?: string | null
  display_name?: string | null
  instance_id?: string | null
}

export interface ShopTradePreview {
  revision: number
  world_time_ms: number
  valid: boolean
  can_execute: boolean
  all_available: boolean
  sufficient_balance: boolean
  give_lines: ShopGiveLineView[]
  receive_lines: ShopReceiveLineView[]
  changed_lines: CheckoutChange[]
  issues: ShopTradeIssue[]
  give_value_cents: number
  receive_value_cents: number
  promo_savings_cents: number
  required_topup_cents: number
  excess_give_value_cents: number
  give_exceeds_receive: boolean
  wallet_vault_cents: number
  vault_balance_after_cents: number
  shortfall_cents: number
  give_item_count: number
  receive_item_count: number
  expected_give_value_cents?: number | null
  expected_receive_value_cents?: number | null
  expected_topup_cents?: number | null
}

export interface ShopReceivedLineResult {
  index: number
  /** `instance`, `stack`, or `bulk` (floatless unique SKU + qty; ids in `purchased_instances`). */
  kind: 'instance' | 'stack' | 'bulk' | string
  instance_id?: string | null
  stack_id?: string | null
  sku: string
  qty: number
  normal_unit_price_cents: number
  unit_price_cents: number
  promo_savings_cents: number
  line_total_cents: number
  promo_id?: string | null
  promo_discount_bps?: number | null
  promo_remaining_qty?: number | null
  promo_qty_limit?: number | null
}

export interface ShopTradeStackResult {
  stack_id: string
  sku: string
  qty: number
  unit_price_cents: number
  total_cents: number
}

export interface ShopGivenStackResult {
  sku: string
  qty: number
  line_value_cents: number
  house_stack_id: string
}

export interface ShopTradeResult {
  revision: number
  world_time_ms: number
  give_lines: ShopGiveLineView[]
  receive_lines: ShopReceivedLineResult[]
  give_value_cents: number
  receive_value_cents: number
  promo_savings_cents: number
  required_topup_cents: number
  balance_before_cents: number
  balance_after_cents: number
  ledger_entry_id: number
  lock_until_ms: number
  tape_entry_ids: number[]
  purchased_instances: string[]
  purchased_stacks: ShopTradeStackResult[]
  removed_instances: string[]
  removed_stacks: ShopGivenStackResult[]
  give_item_count: number
  receive_item_count: number
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
}

export interface WantedCriteria {
  sku?: string | null
  base_id?: string | null
  wear?: string | null
  edition?: string | null
  float_min_micro?: number | null
  float_max_micro?: number | null
  pattern_tier?: string | null
  min_stickers?: number | null
  required_sticker_sku?: string | null
  required_sticker_slot?: number | null
  certified_only?: boolean
  featured_only?: boolean
  crafted_only?: boolean
}

export type WantedStatus = 'open' | 'filled' | 'cancelled' | 'expired'

export interface WantedFill {
  id: string
  seller_id: string
  qty: number
  total_cents: number
  instance_ids: string[]
  stacks: StackLine[]
  at_ms: number
}

export interface WantedAd {
  id: string
  poster_id: string
  poster_kind: 'profile' | 'contact' | 'bot' | string
  poster_profile_id: string | null
  title: string
  criteria: WantedCriteria
  quantity: number
  remaining: number
  filled_units: number
  price_per_unit_cents: number
  partial_fill: boolean
  escrow_remaining_cents: number
  status: WantedStatus
  created_at_ms: number
  expires_at_ms: number
  fills: WantedFill[]
}

export interface WantedAdView extends WantedAd {
  sku_display_name?: string | null
  base_display_name?: string | null
  required_sticker_display_name?: string | null
  match_units: number
  for_you: boolean
}

export interface WantedAdsResponse {
  items: WantedAdView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface WantedMatchesResponse {
  ad_id: string
  matches: Array<{
    kind: 'instance' | 'stack' | string
    instance_id: string | null
    sku: string
    qty: number
  }>
  total_matches: number
  total_units: number
  revision: number
  world_time_ms: number
}

export interface WantedAdRequest {
  criteria: WantedCriteria
  quantity: number
  price_per_unit_cents: number
  partial_fill: boolean
  duration_ms?: number | null
  title: string
}

export interface WantedFulfillRequest {
  instance_ids: string[]
  stacks: StackLine[]
}

export interface WantedFulfillResult {
  ad_id: string
  qty: number
  payout_cents: number
  commission_cents: number
  realized_pnl_cents: number
  buyer_id: string
  seller_id: string
  tape_ids: number[]
  remaining_units: number
  status: WantedStatus
  delivered_instance_ids: string[]
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
}

export type QuietArchetype =
  | 'impatient_fund'
  | 'discreet_collector'
  | 'stealth_accumulator'
  | 'liquidity_seeker'
  | 'rebalancing_desk'

export interface QuietIndication {
  id: string
  counterparty_id: string
  label: string
  side: 'bid' | 'ask'
  sku: string
  /** Additive server-resolved catalog display name. */
  display_name?: string | null
  stackable: boolean
  qty_total: number
  qty_remaining: number
  pct_bps: number
  created_at_ms: number
  expires_at_ms: number
}

export interface QuietIndicationsResponse {
  items: QuietIndication[]
  total: number
  revision: number
  world_time_ms: number
}

export interface QuietExposureView {
  profile_id: string
  exposure: number
  cooling_off: boolean
  cooling_off_threshold: number
  resume_threshold: number
  penalty_bps: number
  leak_count: number
  last_leak_tier: string | null
}

export interface QuietDealRequest {
  counterparty_id?: string | null
  give_instances: string[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_stacks: StackLine[]
  give_pct_bps?: number | null
  receive_pct_bps?: number | null
  profile_topup_cents: number
  counterparty_topup_cents: number
  message?: string | null
}

export interface QuietIndicationRequest {
  indication_id: string
  qty: number
  give_instances: string[]
  give_stacks: StackLine[]
}

export type QuietRequest = QuietDealRequest | QuietIndicationRequest

export interface QuietQuotePreview {
  counterparty_id: string
  label: string
  archetype: string
  give_fvm_cents: number
  receive_fvm_cents: number
  give_pct_bps: number
  receive_pct_bps: number
  give_value_cents: number
  receive_value_cents: number
  cut_bps: number
  cut_cents: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  profile_required_vault_cents: number
  profile_vault_balance_cents: number
  counterparty_vault_balance_cents: number
  cost_basis_pool_cents: number
  decision: 'accept' | 'counter' | 'decline'
  counter_profile_topup_cents: number | null
  exposure_before: number
  exposure_after: number
  leak_chance_bps: number
  cooling_off: boolean
  penalty_bps: number
  depth_limit_units: number
  ticket_limit_units: number
  expires_at_ms: number
  reason: string | null
}

export interface QuietBasisStackLot {
  sku: string
  qty: number
  cost_basis_cents: number
  origin_source: string
  promo_purchase: boolean
}

export interface QuietDealEscrow {
  instance_ids: string[]
  stack_lots: QuietBasisStackLot[]
  locked_cash_cents: number
}

export interface QuietDealSettlement {
  deal_id: string
  give_fvm_cents: number
  receive_fvm_cents: number
  give_value_cents: number
  receive_value_cents: number
  cut_cents: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  realized_pnl_cents: number
  cash_income_cents: number
  received_cost_basis_cents: number
  exposure_after: number
  leak_id: string | null
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  settled_at_ms: number
}

export type QuietDealStatus =
  | 'pending_partner'
  | 'countered'
  | 'pending_profile'
  | 'settled'
  | 'declined'
  | 'cancelled'
  | 'expired'

export interface QuietInstanceSummary {
  instance_id: string
  sku: string
  display_name?: string | null
  qty: number
}

export interface QuietDeal {
  id: string
  serial: number
  profile_id: string
  counterparty_id: string
  label: string
  archetype: QuietArchetype
  initiator: string
  status: QuietDealStatus
  indication_id: string | null
  give_instances: string[]
  give_instance_summaries?: QuietInstanceSummary[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_instance_summaries?: QuietInstanceSummary[]
  receive_stacks: StackLine[]
  give_pct_bps: number
  receive_pct_bps: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  counter_profile_topup_cents: number | null
  give_fvm_cents: number
  receive_fvm_cents: number
  give_value_cents: number
  receive_value_cents: number
  cut_bps: number
  cut_cents: number
  expires_at_ms: number
  created_at_ms: number
  message: string | null
  decline_reason: string | null
  escrow: QuietDealEscrow | null
  settlement: QuietDealSettlement | null
}

export interface QuietDealsResponse {
  items: QuietDeal[]
  total: number
  revision: number
  world_time_ms: number
}

export interface QuietLedgerEntry {
  id: string
  deal_id: string
  profile_id: string
  counterparty_id: string
  label: string
  archetype: QuietArchetype
  initiator: string
  give_instances: string[]
  give_instance_summaries?: QuietInstanceSummary[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_instance_summaries?: QuietInstanceSummary[]
  receive_stacks: StackLine[]
  give_fvm_cents: number
  receive_fvm_cents: number
  give_value_cents: number
  receive_value_cents: number
  give_pct_bps: number
  receive_pct_bps: number
  cut_bps: number
  cut_cents: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  realized_pnl_cents: number
  cash_income_cents: number
  received_cost_basis_cents: number
  exposure_before: number
  exposure_after: number
  leaked: boolean
  leak_tier: string | null
  leaked_at_ms: number | null
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  at_ms: number
}

export interface QuietHistoryResponse {
  items: QuietLedgerEntry[]
  total: number
  revision: number
  world_time_ms: number
}

export interface QuietCounterpartyItem {
  kind: string
  instance_id: string | null
  sku: string
  /** Additive server-resolved catalog display name. */
  display_name?: string | null
  qty: number
  float_micro: number | null
  /** Floatless unique SKU (suppress false 0.0000 floats). */
  floatless?: boolean
  wear: string | null
  edition: string | null
  pattern_tier: string | null
  sticker_count: number
  fvm_cents: number
}

export interface QuietCounterpartyInventory {
  id: string
  label: string
  archetype: QuietArchetype
  capital_cents: number
  items: QuietCounterpartyItem[]
}

export interface QuietCounterpartiesResponse {
  items: QuietCounterpartyInventory[]
  total: number
  revision: number
  world_time_ms: number
}

export type LotKind = 'bundle_buy_now' | 'collector_auction' | 'liquidation'
export type LotStatus = 'live' | 'settled' | 'unsold' | 'cancelled'
export type LotBidStatus = 'active' | 'outbid' | 'won' | 'refunded'

export interface LotItemView {
  kind: string
  instance_id: string | null
  sku: string
  qty: number
  fvm_cents: number
}

export interface LotBid {
  id: string
  bidder_id: string
  amount_cents: number
  at_ms: number
  status: LotBidStatus
}

export interface LotAllocation {
  instance_id: string | null
  sku: string
  qty: number
  price_cents: number
}

export interface LotSettlement {
  lot_id: string
  buyer_id: string
  seller_id: string
  hammer_cents: number
  commission_cents: number
  seller_proceeds_cents: number
  listing_fee_cents: number
  allocations: LotAllocation[]
  tape_ids: number[]
  buyer_label?: string | null
  seller_label?: string | null
  buyer_balance_delta_cents?: number | null
  seller_balance_delta_cents?: number | null
  at_ms: number
}

export interface LotView {
  id: string
  kind: LotKind
  status: LotStatus
  owner_id: string
  owner_profile_id: string | null
  title: string
  description: string
  item_count: number
  unit_count: number
  items: LotItemView[]
  preview_locked: boolean
  preview_requires_trust: number | null
  bid_requires_trust: number | null
  can_preview: boolean
  price_cents: number | null
  start_price_cents: number
  reserve_price_cents: number | null
  buy_now_cents: number | null
  current_price_cents: number
  min_increment_cents: number
  min_next_bid_cents: number | null
  highest_bidder_id: string | null
  highest_bid_cents: number | null
  created_at_ms: number
  end_at_ms: number
  extensions: number
  bid_count: number
  bids: LotBid[]
  watcher_count: number
  watching: boolean
  listing_fee_cents: number
  source: string
  reason: string | null
  settlement: LotSettlement | null
  closed_at_ms: number | null
}

export interface LotsResponse {
  items: LotView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface BundlePreview {
  fvm_total_cents: number
  suggested_price_cents: number
  suggested_discount_bps: number
  item_count: number
  unit_count: number
  duration_ms: number
  price_warning: string | null
}

export interface CreateBundleRequest {
  instances: string[]
  stacks: StackLine[]
  price_cents: number
  duration_days: number
  title?: string
  description?: string
}

export interface CreateAuctionRequest {
  title: string
  description: string
  instances: string[]
  stacks: StackLine[]
  start_price_cents: number
  reserve_price_cents?: number | null
  buy_now_cents?: number | null
  duration_ms: number
}

export interface MyBidView {
  lot_id: string
  bid_id: string
  amount_cents: number
  status: LotBidStatus
  at_ms: number
  kind: LotKind
  title: string
  lot_status: LotStatus
  current_price_cents: number
  end_at_ms: number
}

export interface MyLotsResponse {
  lots: LotView[]
  bids: MyBidView[]
  watching: LotView[]
  total_lots: number
  total_bids: number
  total_watching: number
  revision: number
  world_time_ms: number
}

/* -------------------------------------------------------------------------- */
/* Task 15 — Quests, paths, journal and Armory                               */
/* -------------------------------------------------------------------------- */

export type QuestCategory =
  | 'campaign'
  | 'contact'
  | 'weekly'
  | 'daily'
  | 'job'
  | 'armory'
  | 'legacy'
  | string

export type QuestStatus =
  | 'available'
  | 'active'
  | 'choice_required'
  | 'completed'
  | 'claimed'
  | 'expired'
  | 'declined'

export interface ObjectiveFilters {
  venue?: string[] | null
  category?: string | null
  rarity?: string | null
  base_id?: string | null
  sku?: string | null
  wear?: string | null
  edition?: string | null
  promo?: boolean | null
  contact?: string | null
  event_kinds?: string[] | null
  source?: string | null
  quest_category?: string | null
  min_sticker_count?: number | null
  container_kind?: string | null
  article_channel?: string | null
  min_float_micro?: number | null
  max_float_micro?: number | null
}

export interface ObjectiveView {
  kind: string
  target_count: number
  current_count: number
  target_value_cents: number | null
  current_value_cents: number
  completed: boolean
  description: string | null
  filters: ObjectiveFilters | null
}

export interface LootSpec {
  category?: string | null
  rarity?: string | null
  base_id?: string | null
  sku?: string | null
  /** Additive server-resolved catalog display name for the loot target. */
  loot_name?: string | null
  quantity: number
  note?: string | null
}

export interface RewardDef {
  kind: string
  wallet?: string | null
  amount_cents?: number | null
  xp?: number | null
  trust_amount?: number | null
  contact?: string | null
  loot?: LootSpec | null
  title_id?: string | null
  credits?: number | null
}

export interface ChoiceEffectDef {
  kind: string
  contact?: string | null
  delta?: number | null
  flag?: string | null
  reward?: RewardDef | null
}

export interface ChoiceDef {
  id: string
  prompt: string
  effects: ChoiceEffectDef[]
  journal: string
}

export interface Prerequisites {
  quests?: string[]
  flags?: string[]
  trust?: Array<{ contact?: string; min_level?: number }>
}

export interface QuestView {
  id: string
  category: QuestCategory
  path: string | null
  title: string
  description: string
  giver: string
  chapter: number | null
  act: number | null
  status: QuestStatus
  visibility: string
  reset_group: string | null
  period_key: string | null
  accepted_at_ms: number | null
  completed_at_ms: number | null
  claimed_at_ms: number | null
  expires_at_ms: number | null
  chosen_choice: string | null
  objectives: ObjectiveView[]
  optional_objectives: ObjectiveView[]
  choices: ChoiceDef[]
  rewards: RewardDef[]
  prerequisites: Prerequisites
  time_limit_ms: number | null
  repeatable: boolean
  precomplete_on_activate: boolean
  requires_active_path: boolean
  contact_questline: string | null
  milestone: number | null
  journal: string
  tags: string[]
  tracked: boolean
  optional_done: boolean
  in_current_pool: boolean
}

export interface QuestActiveLimits {
  daily_active: number
  daily_max: number
  jobs_active: number
  jobs_max: number
}

export interface CampaignProgress {
  current_chapter: number
  current_act: number
  completed_chapters: number[]
  paths_unlocked: boolean
  legacy_unlocked: boolean
}

export interface QuestsResponse {
  items: QuestView[]
  total: number
  profile_xp?: number
  groups: Partial<Record<QuestCategory, QuestView[]>>
  tracked: string[]
  active_limits: QuestActiveLimits
  campaign: CampaignProgress
  active_path: string | null
  revision: number
  world_time_ms: number
}

export interface QuestClaimRewards {
  cash: Array<{ wallet: string; base_cents: number; amount_cents: number }>
  xp: number
  trust: Array<{ contact: string; amount: number; old_level: number; new_level: number }>
  armory_credits: number
  titles: string[]
  unlocked_contacts: string[]
  loot: Array<{
    sku: string
    qty: number
    instance_id: string | null
    stack_id: string | null
    cost_basis_cents: number
    unlock_at_ms: number
  }>
}

export interface QuestClaimOutcome {
  quest: QuestView
  rewards: QuestClaimRewards
}

export interface QuestChooseOutcome {
  quest: QuestView
  rewards: QuestClaimRewards
}

export interface TrackQuestResult {
  quest_id: string
  tracked: string[]
}

export interface PathView {
  id: string
  name: string
  description: string
  fantasy: string
  title_reward: string
  patrons: string[]
  allies: string[]
  capstone_quest: string
  active: boolean
  capstone_completed: boolean
  unlockable: boolean
}

export interface PathsResponse {
  items: PathView[]
  total: number
  active_path: string | null
  campaign: CampaignProgress
  revision: number
  world_time_ms: number
}

export interface FlagView {
  id: string
  description: string
  set: boolean
}

export interface StoryEntry {
  id: number
  at_ms: number
  world_time_ms: number
  kind: string
  quest_id: string | null
  choice_id: string | null
  flag: string | null
  title_id: string | null
  text: string
}

export interface JournalView {
  campaign: CampaignProgress
  active_path: string | null
  paths: PathView[]
  flags: FlagView[]
  story: StoryEntry[]
  titles: string[]
  legacy_unlocked: boolean
}

export interface ArmoryOffer {
  id: string
  rotation_index: number
  theme: string
  sku: string
  base_id: string
  name: string
  category: string
  rarity: string
  collection: string | null
  item_type: string
  stackable: boolean
  qty: number
  cost_credits: number
  profile_limit: number
}

export interface ArmoryOfferView extends ArmoryOffer {
  estimated_fvm_cents: number
  redeemed: number
  remaining_limit: number
  affordable: boolean
  can_redeem: boolean
}

export interface ArmoryRotationView {
  rotation_index: number
  theme: string
  started_at_ms: number
  ends_at_ms: number
  rotation_weeks: number
  remaining_ms: number
}

export interface ArmoryPass {
  id: string
  activated_at_ms: number
  xp_credit_progress: number
  completed: boolean
  completed_at_ms: number | null
  rotation_index: number
  credits_earned: number
}

export interface ArmoryPassesView {
  max_active_passes: number
  active_count: number
  free_slots: number
  pass_price_cents: number
  credits_per_pass: number
  xp_per_credit: number
  xp_target: number
  passes: ArmoryPass[]
}

export interface ArmoryStatusView {
  rotation: ArmoryRotationView
  passes: ArmoryPassesView
  credits: number
  xp_event_caps_per_day: Record<string, number>
  preview_lead_days: number
  offers: ArmoryOfferView[]
  offer_count: number
}

export interface ArmoryOffersResponse {
  items: ArmoryOfferView[]
  total: number
  rotation: ArmoryRotationView
  revision: number
  world_time_ms: number
}

export interface ArmoryChallengesResponse {
  items: QuestView[]
  total: number
  rotation: ArmoryRotationView
  revision: number
  world_time_ms: number
}

export interface ArmoryRedemption {
  id: string
  offer_id: string
  rotation_index: number
  sku: string
  qty: number
  cost_credits: number
  instance_id: string | null
  stack_id: string | null
  world_time_ms: number
  unlock_at_ms: number
}

export interface ArmoryRotationRecord {
  rotation_index: number
  observed_at_ms: number
  ends_at_ms: number
}

export interface ArmoryHistoryView {
  credits: number
  lifetime_credits_earned: number
  lifetime_credits_spent: number
  lifetime_redemptions: number
  redemptions: ArmoryRedemption[]
  rotations: ArmoryRotationRecord[]
}

export interface ArmoryRedeemResult {
  offer: ArmoryOffer
  redemption: ArmoryRedemption
  credits_after: number
  cost_basis_cents: number
}

export interface BuyPassResult {
  pass: ArmoryPass
  passes: ArmoryPassesView
  credits: number
}

// ---------------------------------------------------------------------------
// Vault Predictions (Task 10 API)
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Credit / Inventory Lombard (Task 10 API)
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Office / HQ (Task 10 API)
// ---------------------------------------------------------------------------

export interface OfficeSlots {
  display: number
  wall: number
  desk_floor: number
}

export interface OfficeCatalogItemView {
  id: string
  name: string
  description: string
  slot: string
  color: string
  unlock_kind: string
  unlock_description: string
  unlocked: boolean
}

export interface OfficeThemeView {
  id: string
  name: string
  description: string
  wall: Record<string, unknown>
  floor: Record<string, unknown>
  unlock_kind: string
  unlock_description: string
  unlocked: boolean
}

export interface OfficeCatalogView {
  slots: OfficeSlots
  themes: OfficeThemeView[]
  furniture: OfficeCatalogItemView[]
  decor: OfficeCatalogItemView[]
}

export interface OfficeDisplayItem {
  kind: 'instance' | 'stack' | string
  id: string
  sku: string
}

export interface OfficeDisplayView {
  slot_index: number
  kind: string
  id: string
  sku: string
  name: string
  category: string | null
  stickers: number
}

export interface OfficeGuestNote {
  id: number
  author_id: string
  author_name: string
  author_kind: string
  tone: string
  text: string
  at_ms: number
  template_id: string
}

export interface OfficeLayout {
  theme: string
  furniture: Record<string, string>
  wall: Array<string | null>
  floor: Array<string | null>
  trophies: Array<string | null>
  display: Array<OfficeDisplayItem | null>
}

export interface OfficeView {
  profile_id: string
  theme: string
  furniture: Record<string, string>
  wall: Array<string | null>
  floor: Array<string | null>
  trophies: Array<string | null>
  display: Array<OfficeDisplayItem | null>
  display_items: OfficeDisplayView[]
  guestbook: OfficeGuestNote[]
  visits: number
  last_refresh_ms: number
  catalog: OfficeCatalogView
}

export interface OfficeResponse {
  revision: number
  world_time_ms: number
  office: OfficeView
}

export interface OfficePublicView {
  profile_id: string
  name: string
  avatar: Avatar
  theme: string
  theme_name: string
  furniture: Record<string, string>
  wall: Array<string | null>
  floor: Array<string | null>
  trophies: Array<string | null>
  display_items: OfficeDisplayView[]
  guestbook: OfficeGuestNote[]
  visits: number
}

export interface OfficePublicResponse extends OfficePublicView {
  revision: number
  world_time_ms: number
}

export interface OfficeLayoutSaveResponse {
  revision: number
  world_time_ms: number
  layout: OfficeLayout
  office: OfficeView
}

export interface OfficeGuestbookResponse {
  revision: number
  world_time_ms: number
  new_notes: OfficeGuestNote[]
  office: OfficeView
}

export interface OfficeVisitResponse {
  revision: number
  world_time_ms: number
  visits: number
  office: OfficePublicView
}

// ---------------------------------------------------------------------------
// Newsroom, Gazette, Wires, Calendar additions (Task 9 API)
// ---------------------------------------------------------------------------

export interface NewsArticle {
  id: string
  category: string
  channel: string
  section: string | null
  headline: string
  lead: string
  body: string
  author: string
  author_initials: string
  author_color: string
  world_time_ms: number
  related_skus: string[]
  event_id: string | null
  rumor_id: string | null
  credibility: string | null
  credibility_bps: number | null
  featured_items: string[]
  wire_id: string | null
  gazette_issue: number | null
  is_rumor: boolean
  tone: string
}

export interface NewsListResponse {
  items: NewsArticle[]
  total: number
  page: number
  per_page: number
  total_pages: number
  revision: number
  world_time_ms: number
}

export interface NewsDetailResponse extends NewsArticle {
  revision: number
  world_time_ms: number
}

export interface WireChannelInfo {
  id: string
  name: string
  cadence: string
  tone: string
}

export interface WireEntry {
  id: number
  channel: string
  headline: string
  body: string
  author: string
  world_time_ms: number
  related_skus: string[]
  event_id: string | null
  trigger: string
  featured_items: string[]
}

export interface WiresResponse {
  items: WireEntry[]
  total: number
  next_cursor: number | null
  channels: WireChannelInfo[]
  revision: number
  world_time_ms: number
}

export interface GazetteSummary {
  issue_number: number
  reported_week_index: number
  title: string
  cover_headline: string
  cover_lead: string
  week_start_ms: number
  week_end_ms: number
  published_at_ms: number
  featured_items: string[]
}

export interface GazetteCurrentPreview {
  issue_number: number
  reported_week_index: number
  title: string
  cover_headline: string
  cover_lead: string
  week_start_ms: number
  week_end_ms: number
  published: boolean
}

export interface GazetteListResponse {
  items: GazetteSummary[]
  total: number
  current: GazetteCurrentPreview
  revision: number
  world_time_ms: number
}

export interface GazettePrintRow {
  tape_id: number
  sku: string
  item_name: string
  qty: number
  unit_price_cents: number
  gross_cents: number
  venue: string
  buyer: string
  seller: string
  world_time_ms: number
}

export interface GazetteFlipRow {
  handle: string
  sku: string
  item_name: string
  qty: number
  buy_price_cents: number
  sell_price_cents: number
  profit_cents: number
}

export interface GazetteLeagueRow {
  rank: number
  participant_id: string
  participant_type: string
  name: string
  status: string
  score_cents: number
  delta_net_worth_cents: number
  status_note: string
}

export interface GazetteLeagueTable {
  division_id: string
  division_name: string
  rows: GazetteLeagueRow[]
}

export interface ObituaryRecord {
  id: number
  firm_id: string
  firm_name: string
  archetype: string
  closed_at_ms: number
  lots_pending: number
  note: string
}

export interface GazetteArmoryReview {
  rotation_index: number
  theme: string
  passes_bought_total: number
  redemptions_total: number
  credits_spent_total: number
  summary: string
}

export interface GazetteRumorVerdict {
  rumor_id: string
  topic: string
  headline: string
  credibility: string
  verdict: string
  resolved_at_ms: number | null
}

export interface GazetteAnalystDesk {
  sample_size: number
  median_change_bps: number
  bullish_symbols: string[]
  bearish_symbols: string[]
  summary: string
}

export interface GazetteRivalRow {
  profile_id: string
  rival_id: string
  rival_name: string
  rivalry_label: string
  shared_skus: number
  challenges_played: number
  challenges_won: number
}

export interface GazetteFirmReport {
  firm_id: string
  firm_name: string
  title: string
  body: string
  net_worth_change_cents: number
  realized_pnl_cents: number
  unrealized_pnl_cents: number
  top_positions: string[]
  outlook: string
}

export interface GazetteLeakRow {
  tier: string
  headline: string
  sku: string
  qty: number
  value_cents: number
  credibility_bps: number
  at_ms: number
}

export interface GazetteIssue {
  issue_number: number
  reported_week_index: number
  week_start_ms: number
  week_end_ms: number
  published_at_ms: number
  title: string
  cover_headline: string
  cover_lead: string
  cover_body: string
  cover_sku: string | null
  top_headlines: NewsArticle[]
  index_summary: IndexSummary
  top_prints: GazettePrintRow[]
  top_flips: GazetteFlipRow[]
  league_tables: GazetteLeagueTable[]
  obituaries: ObituaryRecord[]
  armory_review: GazetteArmoryReview
  rumor_verdicts: GazetteRumorVerdict[]
  analyst_desk: GazetteAnalystDesk
  rival_watch: GazetteRivalRow[]
  firm_reports: GazetteFirmReport[]
  quiet_leaks: GazetteLeakRow[]
  upcoming: KnownEvent[]
  articles: NewsArticle[]
  featured_items: string[]
  sections: string[]
}

export interface GazetteDetailResponse extends GazetteIssue {
  revision: number
  world_time_ms: number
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

export interface NewsReadResponse {
  revision: number
  world_time_ms: number
  id: string
  profile_id: string
  channel: string
  rumor: boolean
  read: boolean
}

// ---------------------------------------------------------------------------
// Analyst Desk (Task 9 API)
// ---------------------------------------------------------------------------

export interface AnalystPersona {
  id: string
  name: string
  style?: string
  home_categories?: string[]
  firm_id?: string
  [key: string]: unknown
}

export interface ConsensusListResponse {
  items: ConsensusSnapshot[]
  total: number
  page: number
  per_page: number
  total_pages: number
  day: number
  analysts: AnalystPersona[]
  revision: number
  world_time_ms: number
}

export interface SentimentResponse {
  revision: number
  world_time_ms: number
  day: number
  bullish_bps: number
  bearish_bps: number
  neutral_bps: number
  sample_size: number
  updated_at_ms: number
  analysts: AnalystPersona[]
}

// ---------------------------------------------------------------------------
// Rivals, challenges, league and leaderboard (Task 9 API)
// ---------------------------------------------------------------------------

export type FirstSharedMove = 'profile' | 'rival' | 'none'

export interface RivalryLedgerEntry {
  rival_id: string
  shared_skus: string[]
  profile_volume_cents: number
  rival_volume_cents: number
  profile_public_pnl_cents: number
  rival_public_pnl_cents: number
  profile_auction_wins: number
  rival_auction_wins: number
  profile_wanted_posts: number
  rival_wanted_posts: number
  first_shared_move: FirstSharedMove
  rivalry_score: number
  rivalry_label: string
  challenges_played: number
  challenges_won: number
}

export interface RivalMessageView {
  id: number
  rival_id: string
  subject: string
  body: string
  at_ms: number
  read: boolean
}

export interface ChallengeReward {
  kind: string
  wallet: string | null
  amount_cents: number | null
  title_id: string | null
  note: string | null
}

export interface ChallengeProgressView {
  id: string
  rival_id: string
  template_id: string
  name: string
  description: string
  status: string
  objective_kind: string
  target_count: number
  current_value: number
  required_value: number
  rival_progress_value: number
  sponsor: string
  rewards: ChallengeReward[]
  created_at_ms: number
  accepted_at_ms: number | null
  ends_at_ms: number | null
  can_accept: boolean
  can_claim: boolean
  progress_bps: number
}

export interface RivalView {
  firm_id: string
  name: string
  spokesperson: string
  archetype: string
  archetype_label: string
  initials: string
  avatar_color: string
  tagline: string
  bio: string
  home_categories: string[]
  risk_profile: string
  capital_tier: number
  capital_condition: string
  public_volume_cents: number
  public_prints: number
  net_worth_cents?: number
  realized_pnl_cents?: number
  unrealized_pnl_cents?: number
  fees_cents?: number
  weekly_budget_cents?: number
  status?: string
  strategy_style?: string
  risk_tolerance_bps?: number
  horizon_ticks?: number
  career_tier?: number
  reputation?: number
  trust_bps?: number
  parent_firm_id?: string | null
  aliases?: string[]
  faction_id?: string | null
  faction_name?: string | null
  assigned_at_ms: number
  path: string
  ledger: RivalryLedgerEntry
  challenges: ChallengeProgressView[]
  messages: RivalMessageView[]
}

export interface NpcRivalryView {
  key: string
  firm_a: string
  firm_b: string
  firm_a_name: string
  firm_b_name: string
  shared_skus: string[]
  shared_sku_names: string[]
  top_sku?: string | null
  top_sku_name: string
  a_fills: number
  b_fills: number
  a_volume_cents: number
  b_volume_cents: number
  a_liquidity_share_bps: number
  b_liquidity_share_bps: number
  price_war_bps: number
  competition_score: number
  intensity_bps: number
  status: string
  first_seen_ms: number
  last_updated_ms: number
  history_points: number
}

export interface NpcRivalryStats {
  total_pairs: number
  active_pairs: number
  archived_pairs: number
  max_intensity_bps: number
  tracked_shared_skus: number
}

export interface RivalChallengeTemplateView {
  id: string
  name: string
  description: string
  duration_days: number
  objective_kind: string
  target_count: number
  sponsor: string
}

export interface RivalsResponse {
  profile_id: string | null
  path: string | null
  tier: number | null
  rivals: RivalView[]
  challenges: ChallengeProgressView[]
  templates: RivalChallengeTemplateView[]
  inbox: RivalMessageView[]
  npc_rivalries?: NpcRivalryView[]
  npc_rivalry_stats?: NpcRivalryStats
  npc_challenges?: NpcChallengeView[]
  revision: number
  world_time_ms: number
}

export interface RivalProfileResponse {
  firm: RivalView
  recent_public_prints: TapeEntry[]
  ledger_with_profiles: RivalryLedgerEntry[]
  npc_rivalries?: NpcRivalryView[]
  npc_challenges?: NpcChallengeView[]
  revision: number
  world_time_ms: number
}

export interface ChallengeMutationResponse {
  revision: number
  world_time_ms: number
  challenge: ChallengeProgressView
  titles?: string[]
}

export interface DivisionRewardTier {
  tier: string
  rewards: string[]
}

export interface DivisionMetaView {
  id: string
  name: string
  color: string
  order: number
  cohort_min: number
  cohort_max: number
  reward_table: DivisionRewardTier[]
}

export interface WeekSnapshot {
  week_index: number
  snapshot_at_ms: number
  net_worth_cents: number
  external_inflow_cents: number
  liquidation_value_cents: number
  peak_net_worth_cents: number
  low_net_worth_cents: number
  activity_actions: number
  stat_digest: number
}

export interface LeagueLiveRow {
  participant_id: string
  participant_type: string
  name: string
  status: string
  score_cents: number
  delta_net_worth_cents: number
  external_inflows_cents: number
  liquidation_value_cents: number
  drawdown_bps: number
  actions: number
  rank: number
  rival: boolean
}

export interface LeagueMembershipView {
  profile_id: string
  division_id: string
  division_name: string
  division_color: string
  season_index: number
  season_week: number
  joined_week: number
  joined_at_ms: number
  current_snapshot: WeekSnapshot | null
  current_row: LeagueLiveRow | null
}

export interface LeagueRow {
  participant_id: string
  participant_type: string
  name: string
  division_id: string
  rank: number
  status: string
  score_cents: number
  delta_net_worth_cents: number
  external_inflows_cents: number
  liquidation_value_cents: number
  drawdown_bps: number
  actions: number
  achieved_at_ms: number
  start_net_worth_cents: number
  end_net_worth_cents: number
  rival: boolean
}

export interface DivisionWeekResult {
  division_id: string
  rows: LeagueRow[]
  promotions: string[]
  demotions: string[]
  top_reward_ids: string[]
}

export interface LeagueWeekRecord {
  week_index: number
  season_index: number
  settled_at_ms: number
  divisions: Record<string, DivisionWeekResult>
}

export interface SeasonChampion {
  division_id: string
  profile_id: string | null
  bot_id: string | null
  name: string
  points_cents: number
}

export interface SeasonStandingRow {
  participant_id: string
  participant_type: string
  name: string
  division_id: string
  points_cents: number
  weeks_played: number
}

export interface LeagueSeasonRecord {
  season_index: number
  start_week: number
  end_week: number
  completed: boolean
  completed_at_ms: number | null
  champions: Record<string, SeasonChampion>
  standings: Record<string, SeasonStandingRow[]>
  rewards_granted: boolean
  weeks_counted: number[]
}

export interface LeagueTrophy {
  season_index: number
  division_id: string
  title: string
  awarded_at_ms: number
}

export interface LeagueView {
  season_weeks: number
  season_index: number
  season_week: number
  weeks_remaining_in_season: number
  current_week_index: number
  week_start_ms: number
  week_ends_at_ms: number
  season_ends_at_ms: number
  divisions: DivisionMetaView[]
  membership: LeagueMembershipView | null
  current_tables: GazetteLeagueTable[]
  last_settled_week: LeagueWeekRecord | null
  seasons: LeagueSeasonRecord[]
  trophies: LeagueTrophy[]
  joined: boolean
  revision: number
  world_time_ms: number
}

export interface LeagueJoinResponse {
  revision: number
  world_time_ms: number
  joined: boolean
  membership: LeagueMembershipView
}

export interface LeagueLeaveResponse {
  revision: number
  world_time_ms: number
  left: boolean
  membership: unknown
}

export interface LeaderboardItem {
  rank: number
  participant_id: string
  participant_type: 'profile' | 'bot' | string
  name: string
  initials: string
  avatar_color: string
  archetype: string | null
  difficulty: string | null
  division_id: string | null
  titles: string[]
  net_worth_cents: number
  change_7d_cents: number | null
  week_score_cents: number | null
  external_inflow_cents: number
  realized_pnl_cents?: number
  unrealized_pnl_cents?: number
  fees_cents?: number
  status?: string
}

export interface LeaderboardResponse {
  items: LeaderboardItem[]
  total: number
  profiles_count: number
  bots_count: number
  limit?: number
  next_cursor?: string | null
  revision: number
  world_time_ms: number
}

// ---------------------------------------------------------------------------
// Regime / float (Task 11 API)
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Trade Journal annotations (Task 16 R5)
// ---------------------------------------------------------------------------

export interface TradeJournalAnnotation {
  entry_id: string
  tags: string[]
  note: string
  thesis: string
  updated_at_ms: number
}

export interface TradeJournalListResponse {
  revision: number
  world_time_ms: number
  profile_id: string
  items: TradeJournalAnnotation[]
  total: number
}

export interface TradeJournalNoteResponse {
  revision: number
  world_time_ms: number
  note: TradeJournalAnnotation
}

export interface TradeJournalDeleteResponse {
  revision: number
  world_time_ms: number
  entry_id: string
  removed: boolean
}

export interface TradeJournalNoteRequest {
  tags?: string[]
  note?: string
  thesis?: string
}

// ---------------------------------------------------------------------------
// Operator / Control Room DTOs
// ---------------------------------------------------------------------------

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
