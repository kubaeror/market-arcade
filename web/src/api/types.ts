/**
 * Public API type surface. Declarations are split into domain modules under
 * `./types/*`; this file re-exports them and temporarily keeps the declarations
 * that have not been moved yet (W1-2/W1-3).
 */

import type {
  AgentCareerEvent,
  AgentRebrandRecord,
  Avatar,
  Balances,
  CatchupRecord,
  Difficulty,
  IndexSummary,
  KnownEvent,
  SessionInfo,
  StackLine,
  Wallet,
} from './types/core'
import type { ConsensusSnapshot, TapeEntry } from './types/market'

export * from './types/core'
export * from './types/market'
export * from './types/vault'
export * from './types/inventory'
export * from './types/exchange'
export * from './types/shop'
export * from './types/quests'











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































// ---------------------------------------------------------------------------
// VAULT730 storefront, checkout, buyback and intake (Task 6 API)
// ---------------------------------------------------------------------------







// ---------------------------------------------------------------------------
// Lockers, moves and auto-file rule mutations
// ---------------------------------------------------------------------------



// ---------------------------------------------------------------------------
// Container Bay, Trade-Up, sticker craft, pedigree and certification
// ---------------------------------------------------------------------------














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
