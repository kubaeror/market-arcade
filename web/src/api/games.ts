/**
 * VAULT730 Games Arcade API contracts and typed calls.
 *
 * Mirrors the Rust DTOs in `docs/API.md` (Phase-B games endpoints). The
 * browser never computes odds, EV/RTP or outcomes — only formats server
 * values. Public cached payloads never carry per-profile favorite flags;
 * preferences are merged client-side.
 */

import { request, type QueryParams } from './client'

export type GameCaseFamily =
  | 'standard'
  | 'seasonal'
  | 'chance_1'
  | 'chance_5'
  | 'chance_10'
  | 'coinflip_50_50'
  | 'ultra_0_1'

export type GameCaseRarity =
  | 'common'
  | 'uncommon'
  | 'rare'
  | 'epic'
  | 'legendary'
  | 'mythic'

export type PoolType =
  | 'knife_only'
  | 'glove_only'
  | 'sticker_only'
  | 'agent_only'
  | 'charm_only'
  | 'weapon_only'
  | 'mixed'

export type BattleMode = 'highest' | 'underdog'

export type GameCaseSort =
  | 'rarity'
  | 'price'
  | 'family'
  | 'name'
  | 'top_chance'
  | 'season'

export type GameSortOrder = 'asc' | 'desc'

export type GameCaseUnavailableReason = 'season' | 'event'

export type GameOutcomeKind = 'instance' | 'stack'

export type GameResultItemKind = 'instance' | 'stack'

export interface GameCaseQueryParams {
  family?: GameCaseFamily
  season?: string
  available?: boolean
  rarity?: GameCaseRarity
  pool_type?: PoolType
  event_tag?: string
  sort?: GameCaseSort
  order?: GameSortOrder
}

export interface GameCaseTheme {
  palette: string
  icon: string
  accent: string
  hero_skus: string[]
}

export interface SeasonTheme {
  palette: string
  icon: string
  accent: string
}

export interface SeasonInfo {
  season_index: number
  season_number: number
  id: string
  name: string
  theme: SeasonTheme
  started_at_ms: number
  ends_at_ms: number
  remaining_ms: number
  next_season_id: string
  day_index: number
}

export interface GameCaseCard {
  id: string
  name: string
  description: string
  family: GameCaseFamily
  rarity: GameCaseRarity
  pool_type: PoolType
  season_id: string | null
  event_tag: string | null
  price_cents: number
  top_chance_bps: number
  theme: GameCaseTheme
  tags: string[]
  available: boolean
  unavailable_reason: GameCaseUnavailableReason | null
  reference_ev_cents: number
  reference_rtp_bps: number
  live_ev_cents: number
  live_rtp_bps: number
  drop_count: number
  pricing_source: string
}

export interface GameCaseDropView {
  sku: string
  name: string
  image: string
  category: string
  rarity: string
  stackable: boolean
  probability_bps: number
  is_top_tier: boolean
  expected_intrinsic_value_cents: number
  live_intrinsic_value_cents: number
}

export interface GameCaseDetail {
  card: GameCaseCard
  drop_table: GameCaseDropView[]
}

export interface UpgraderRulesView {
  house_edge_bps: number
  max_chance_bps: number
  min_raw_chance_bps: number
  max_stake_units: number
  max_plan_steps: number
  presets: string[]
}

export interface BattleRulesView {
  modes: BattleMode[]
  min_cases: number
  max_cases: number
  min_opponents: number
  max_opponents: number
}

export interface BattleCaseInfo {
  id: string
  name: string
  price_cents: number
  rarity: GameCaseRarity
  pool_type: PoolType
  available: boolean
  unavailable_reason: GameCaseUnavailableReason | null
  theme: GameCaseTheme
}

export interface BattleBotView {
  firm_id: string
  actor_id: string
  name: string
  archetype: string
  initials: string
  avatar_color: string
  vault_balance_cents: number
  weekly_budget_remaining_cents: number
}

export interface BattleRequest {
  case_ids: string[]
  opponents: number
  mode: BattleMode
}

export interface BattleQuote {
  valid: boolean
  errors: GameValidationIssue[]
  mode: BattleMode
  case_ids: string[]
  case_cards: BattleCaseInfo[]
  entry_fee_cents: number | null
  opponents: number
  eligible_bots: BattleBotView[]
  selected_bots: BattleBotView[]
  can_execute: boolean
}

/** Compact per-seat battle outcome envelope with its case sequence index. */
export interface BattleOutcomeWire {
  case_index: number
  outcome: GameOutcomeWire
}

export interface BattleSeatResult {
  seat_index: number
  actor_id: string
  actor_kind: string
  actor_name: string
  is_winner: boolean
  entry_fee_cents: number
  outcome_value_cents: number
  outcomes: BattleOutcomeWire[]
}

export interface BattleTieBreak {
  tied_seats: number[]
  roll_bps: number
  winner_seat: number
}

export interface BattleResult {
  record_id: string
  serial: number
  mode: BattleMode
  case_ids: string[]
  case_cards: BattleCaseInfo[]
  entry_fee_cents: number
  seats: BattleSeatResult[]
  winner_seat: number
  tie_break: BattleTieBreak | null
  player_net_cents: number
  player_outcome_value_cents: number
  total_outcome_value_cents: number
  message: string
  auto_sell?: GameAutoSellResult | null
}

export interface GameCasesOverview {
  available: boolean
  games_version: string | null
  case_count: number
  current_season: SeasonInfo | null
  case_of_day: string | null
  cases: GameCaseCard[]
  upgrader_rules: UpgraderRulesView
  battle_rules: BattleRulesView
}

export interface OpenGameCasesRequest {
  qty?: number
}

export interface GameOutcomeWire {
  kind: GameOutcomeKind
  item_id: string
  sku: string
  display_name?: string | null
  estimated_value_cents: number
  roll_bps: number
  float_micro?: number | null
  pattern_tier?: string | null
  pattern_seed?: number | null
}

export interface OpenGameCasesResult {
  record_id: string
  serial: number
  case_id: string
  qty: number
  price_per_open_cents: number
  total_cost_cents: number
  outcomes: GameOutcomeWire[]
  total_estimated_value_cents: number
  best_value_cents: number
  big_pull_count: number
  message: string
  auto_sell?: GameAutoSellResult | null
}

/** Compact persisted history outcome tuple `[i|s, item_id, sku, value, roll, float, pattern_tier, pattern_seed]`. */
export type CompactOutcome = [
  'i' | 's',
  string,
  string,
  number,
  number,
  number | null,
  string | null,
  number | null,
]

export interface UpgradeInputRecord {
  kind: GameOutcomeKind
  item_id?: string
  stack_id?: string
  sku: string
  qty: number
  total_intrinsic_value_cents: number
  cost_basis_cents: number
}

export interface UpgradeStepRecord {
  step: number
  target_sku: string
  stake_value_cents: number
  target_expected_value_cents: number
  raw_chance_bps: number
  chance_bps: number
  roll_bps: number | null
  won: boolean | null
}

export interface BattleOutcomeRecord {
  case_index: number
  roll_bps: number
  outcome: CompactOutcome
}

export interface BattleSeatRecord {
  seat_index: number
  actor_id: string
  actor_kind: string
  actor_name: string
  outcome_value_cents: number
  outcomes: BattleOutcomeRecord[]
}

export interface BattleTieBreakRecord {
  tied_seats: number[]
  roll_bps: number
  winner_seat: number
}

export interface GameRecordCaseOpen {
  kind: 'case_open'
  id: string
  serial: number
  at_ms: number
  world_time_ms: number
  case_id: string
  family: GameCaseFamily
  rarity: GameCaseRarity
  pool_type: PoolType
  qty: number
  price_per_open_cents: number
  total_cost_cents: number
  outcomes: CompactOutcome[]
  total_estimated_value_cents: number
  best_value_cents: number
  big_pull_count: number
}

export interface GameRecordUpgrade {
  kind: 'upgrade'
  id: string
  serial: number
  at_ms: number
  world_time_ms: number
  input_summaries: UpgradeInputRecord[]
  stake_value_cents: number
  consumed_basis_cents: number
  steps: UpgradeStepRecord[]
  won: boolean
  terminal_step: number | null
  delivered: CompactOutcome | null
  delivered_expected_value_cents: number | null
  delivered_actual_value_cents: number | null
}

export interface GameRecordBattle {
  kind: 'battle'
  id: string
  serial: number
  at_ms: number
  world_time_ms: number
  mode: BattleMode
  case_ids: string[]
  entry_fee_cents: number
  seats: BattleSeatRecord[]
  winner_seat: number
  tie_break: BattleTieBreakRecord | null
  player_net_cents: number
  player_outcome_value_cents: number
}

export type GameRecord = GameRecordCaseOpen | GameRecordUpgrade | GameRecordBattle

export interface GameHistoryPage {
  items: GameRecord[]
  next_cursor: string | null
  total: number
}

export interface ProfileGameStatsView {
  cases_opened: number
  case_open_requests: number
  case_spend_cents: number
  case_prize_value_cents: number
  upgrade_attempts: number
  upgrade_wins: number
  upgrade_plan_wins: number
  upgrade_staked_value_cents: number
  upgrade_target_expected_value_cents: number
  upgrade_delivered_value_cents: number
  battles_played_highest: number
  battles_played_underdog: number
  battles_won_highest: number
  battles_won_underdog: number
  battle_entry_spend_cents: number
  battle_prize_value_cents: number
  largest_single_pull_value_cents: number
  largest_single_pull_at_ms: number
  largest_upgrade_value_cents: number
  largest_upgrade_value_at_ms: number
  best_upgrade_multiplier_bps: number
  best_upgrade_multiplier_at_ms: number
  last_battle_win_at_ms: number
  last_underdog_win_at_ms: number
  knife_only_cases_opened: number
  family_counts: Record<string, number>
  pool_type_counts: Record<string, number>
}

export interface SeasonProgressView {
  season_number: number
  season_index: number
  xp: number
  cases_opened: number
  knife_only_cases_opened: number
  upgrade_wins: number
  battle_wins: number
  underdog_wins: number
  largest_pull_value_cents: number
  largest_pull_at_ms: number
  largest_upgrade_value_cents: number
  largest_upgrade_multiplier_bps: number
  largest_upgrade_at_ms: number
  claimed_tier_count: number
  claimed_mission_count: number
  xp_at_ms: number
  last_battle_win_at_ms: number
  last_underdog_win_at_ms: number
  last_upgrade_win_at_ms: number
}

export interface GameStatsView {
  lifetime: ProfileGameStatsView
  season: SeasonProgressView
  history_limit: number
}

export interface GameFeedEntry {
  id: string
  at_ms: number
  world_time_ms: number
  kind: string
  actor_id: string
  actor_kind: string
  actor_name: string
  case_id: string | null
  case_rarity: GameCaseRarity | null
  pool_type: PoolType | null
  sku: string | null
  value_cents: number
  mode: BattleMode | null
  big_pull: boolean
}

export interface GameFeedPage {
  items: GameFeedEntry[]
  total: number
}

export interface GamesPreferences {
  favorite_case_ids: string[]
  favorite_target_skus: string[]
  instant_resolve: boolean
  default_battle_mode: BattleMode
  auto_sell_threshold_cents: number | null
}

/** Partial preferences patch; an absent threshold means unchanged, explicit null clears it. */
export interface GamePreferencesPatch {
  favorite_case_ids?: string[]
  favorite_target_skus?: string[]
  instant_resolve?: boolean
  default_battle_mode?: BattleMode
  auto_sell_threshold_cents?: number | null
}

export interface GameAvailability {
  available: boolean
  version: string | null
  case_count: number
  season_count: number
}

export interface GameResultItemRef {
  kind: GameResultItemKind
  item_id: string
  qty?: number
}

/** Result-screen reference to a delivered outcome item, merged client-side with
 * optional lock/promo/availability flags for disabled action states. */
export interface GameOutcomeRef {
  kind: GameResultItemKind
  item_id: string
  sku: string
  display_name?: string | null
  estimated_value_cents?: number
  roll_bps?: number
  float_micro?: number | null
  pattern_tier?: string | null
  pattern_seed?: number | null
  locked?: boolean
  lock_scope?: string | null
  locked_market?: boolean | null
  locked_non_market?: boolean | null
  unlock_at_ms?: number | null
  promo?: boolean
  available?: boolean
  unavailable_reason?: string | null
}

export interface GameResultSellRequest {
  items: GameResultItemRef[]
  threshold_cents?: number | null
}

export interface GameResultItemError {
  item_id: string
  sku: string | null
  display_name?: string | null
  code: string
  message: string
}

export interface GameResultSellLine {
  kind: GameResultItemKind
  item_id: string
  sku: string
  display_name?: string | null
  qty: number
  current_intrinsic_value_cents: number | null
  selected: boolean
  skip_reason: string | null
  buyback_unit_cents: number | null
  buyback_total_cents: number | null
  error: GameResultItemError | null
}

export interface GameResultSellPreview {
  lines: GameResultSellLine[]
  selected_count: number
  total_proceeds_cents: number
  wallet_vault_cents: number
  can_execute: boolean
}

export interface GameResultSoldLine {
  kind: GameResultItemKind
  item_id: string
  sku: string
  qty: number
  current_intrinsic_value_cents: number
  proceeds_cents: number
  ledger_entry_id: number | null
}

export interface GameResultSoldGroup {
  sku: string
  display_name?: string | null
  qty: number
  proceeds_cents: number
}

export interface GameResultSkippedGroup {
  sku: string
  display_name?: string | null
  qty: number
  reason: string
}

/** Server-authoritative opt-in auto-sell summary attached to result creation
 * responses only when the profile saved `auto_sell_threshold_cents`. */
export interface GameAutoSellResult {
  threshold_cents: number
  sold_groups: GameResultSoldGroup[]
  skipped_groups: GameResultSkippedGroup[]
  total_proceeds_cents: number
  wallet_vault_after_cents: number
}

export interface GameResultSellResult {
  sold: GameResultSoldLine[]
  skipped: GameResultSellLine[]
  total_proceeds_cents: number
  wallet_vault_after_cents: number
  sold_groups?: GameResultSoldGroup[]
  skipped_groups?: GameResultSkippedGroup[]
}

export type UpgradePreset = 'x1_5' | 'x2' | 'x5' | 'x10' | 'fifty_fifty'

export interface UpgradeStackInput {
  sku: string
  qty: number
}

export interface UpgradeStepRequest {
  target_sku: string
}

export interface UpgradeRequest {
  instance_ids: string[]
  stacks: UpgradeStackInput[]
  target_sku?: string
  steps?: UpgradeStepRequest[]
}

export interface UpgradeInputSummary {
  kind: GameOutcomeKind
  item_id?: string
  stack_id?: string
  sku: string
  qty: number
  unit_intrinsic_value_cents: number
  total_intrinsic_value_cents: number
  cost_basis_cents: number
}

export interface UpgradeStepPreview {
  step: number
  target_sku: string
  target_name: string
  target_category: string
  target_rarity: string
  target_image: string
  target_expected_value_cents: number
  stake_value_cents: number
  raw_chance_bps: number
  chance_bps: number
  capped: boolean
  expected_prize_value_cents: number
}

export interface UpgradePreview {
  input_summaries: UpgradeInputSummary[]
  stake_value_cents: number
  expected_basis_cents: number
  eligible_units: number
  requested_units: number
  steps: UpgradeStepPreview[]
  cumulative_success_bps: number
  cumulative_expected_prize_value_cents: number
}

export interface GameValidationIssue {
  code: string
  message: string
  field?: string
}

export interface UpgradePreviewResult {
  valid: boolean
  errors: GameValidationIssue[]
  preview?: UpgradePreview | null
}

export interface UpgradeStepResult {
  step: number
  target_sku: string
  stake_value_cents: number
  target_expected_value_cents: number
  raw_chance_bps: number
  chance_bps: number
  expected_prize_value_cents: number
  roll_bps: number | null
  won: boolean | null
}

export interface UpgradeResult {
  record_id: string
  serial: number
  won: boolean
  input_summaries: UpgradeInputSummary[]
  stake_value_cents: number
  expected_basis_cents: number
  consumed_basis_cents: number
  steps: UpgradeStepResult[]
  terminal_step: number | null
  delivered?: GameOutcomeWire | null
  delivered_expected_value_cents: number | null
  delivered_actual_intrinsic_value_cents: number | null
  message: string
  auto_sell?: GameAutoSellResult | null
}

export interface UpgraderTargetRequest {
  q?: string
  category?: string
  min_value_cents?: number
  max_value_cents?: number
  preset?: UpgradePreset
  stake_value_cents?: number
  favorites_only?: boolean
  cursor?: string
  limit?: number
}

export interface UpgraderTargetView {
  sku: string
  name: string
  category: string
  rarity: string
  image: string
  stackable: boolean
  expected_value_cents: number
  advisory_chance_bps: number | null
  favorite: boolean
}

export interface UpgraderTargetPage {
  items: UpgraderTargetView[]
  total: number
  next_cursor: string | null
}


export type MissionCounter =
  | 'cases_opened'
  | 'knife_only_cases_opened'
  | 'upgrade_wins'
  | 'battle_wins'
  | 'underdog_wins'

export type GameTitleKind = 'title' | 'badge'

export interface PassTierView {
  tier: number
  xp_required: number
  title_id: string
  title_name: string
  unlocked: boolean
  claimed: boolean
}

export interface MissionView {
  id: string
  season_id: string
  counter: MissionCounter
  target: number
  progress: number
  xp_reward: number
  title_id: string
  title_name: string
  complete: boolean
  claimed: boolean
}

export interface AchievementView {
  id: string
  name: string
  description: string
  title_id: string
  title_name: string
  threshold: number
  progress: number
  earned: boolean
  earned_at_ms: number | null
}

export interface EarnedTitleView {
  id: string
  name: string
  kind: GameTitleKind
  earned_at_ms: number
  season_id: string | null
}

export interface GameProgressionView {
  season: SeasonInfo
  xp: number
  current_tier: number
  tiers: PassTierView[]
  missions: MissionView[]
  achievements: AchievementView[]
  titles: EarnedTitleView[]
  forfeiting_unclaimed_tiers: number
  forfeiting_unclaimed_missions: number
  forfeit_warning: string
}

export type ProgressionClaimTarget =
  | { kind: 'pass_tier'; tier: number }
  | { kind: 'mission'; mission_id: string }

export interface ClaimGameProgressionRequest {
  season_index: number
  target: ProgressionClaimTarget
}

export interface ClaimGameProgressionResult {
  claimed: boolean
  target: ProgressionClaimTarget
  season_index: number
  title_id: string | null
  xp_awarded: number
  xp_total: number
}

export type GameLeaderboardScope = 'lifetime' | 'season'

export type GameLeaderboardBoard =
  | 'largest_pull'
  | 'upgrader_value'
  | 'upgrader_multiplier'
  | 'battle_wins'
  | 'underdog_wins'
  | 'season_xp'

export interface GameLeaderboardQueryParams {
  scope: GameLeaderboardScope
  board: GameLeaderboardBoard
  limit?: number
}

export interface GameLeaderboardEntry {
  rank: number
  actor_id: string
  actor_kind: string
  display_name: string
  avatar_initials: string | null
  avatar_color: string | null
  value: number
  value_unit: string
  achieved_at_world_time_ms: number
  season_index: number | null
}

export interface GameLeaderboardPage {
  scope: GameLeaderboardScope
  board: GameLeaderboardBoard
  limit: number
  season: SeasonInfo | null
  entries: GameLeaderboardEntry[]
}

export interface GameEnvelope {
  revision: number
  world_time_ms: number
}

export type GameCasesOverviewResponse = GameEnvelope & GameCasesOverview
export type GameCaseDetailResponse = GameEnvelope & GameCaseDetail
export type OpenCaseResponse = GameEnvelope & OpenGameCasesResult
export type GameHistoryResponse = GameEnvelope & GameHistoryPage
export type GameStatsResponse = GameEnvelope & GameStatsView
export type GamePreferencesResponse = GameEnvelope & GamesPreferences
export type GameFeedResponse = GameEnvelope & GameFeedPage
export type GameResultSellPreviewResponse = GameEnvelope & GameResultSellPreview
export type GameResultSellResultResponse = GameEnvelope & GameResultSellResult
export type UpgraderTargetResponse = GameEnvelope & UpgraderTargetPage
export type UpgradePreviewResponse = GameEnvelope & UpgradePreviewResult
export type UpgradeResultResponse = GameEnvelope & UpgradeResult
export type BattleQuoteResponse = GameEnvelope & BattleQuote
export type BattleResultResponse = GameEnvelope & BattleResult
export type GameProgressionResponse = GameEnvelope & GameProgressionView
export type ClaimGameProgressionResponse = GameEnvelope & ClaimGameProgressionResult
export type GameLeaderboardResponse = GameEnvelope & GameLeaderboardPage

function gameQuery(params: GameCaseQueryParams): QueryParams {
  const query: QueryParams = {}
  if (params.family !== undefined) query.family = params.family
  if (params.season !== undefined) query.season = params.season
  if (params.available !== undefined) query.available = params.available
  if (params.rarity !== undefined) query.rarity = params.rarity
  if (params.pool_type !== undefined) query.pool_type = params.pool_type
  if (params.event_tag !== undefined) query.event_tag = params.event_tag
  if (params.sort !== undefined) query.sort = params.sort
  if (params.order !== undefined) query.order = params.order
  return query
}

const IDEMPOTENCY_HEADER = 'X-Idempotency-Key'

export const gamesApi = {
  overview: (params: GameCaseQueryParams = {}) =>
    request<GameCasesOverviewResponse>('/games/overview', {
      method: 'GET',
      query: gameQuery(params),
    }),
  caseDetail: (caseId: string) =>
    request<GameCaseDetailResponse>(`/games/cases/${encodeURIComponent(caseId)}`),
  openCase: (caseId: string, body: OpenGameCasesRequest, idempotencyKey: string) =>
    request<OpenCaseResponse>(`/games/cases/${encodeURIComponent(caseId)}/open`, {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  history: (params: { cursor?: string; limit?: number } = {}) =>
    request<GameHistoryResponse>('/games/history', {
      method: 'GET',
      query: { cursor: params.cursor, limit: params.limit },
    }),
  stats: () => request<GameStatsResponse>('/games/stats'),
  preferences: () => request<GamePreferencesResponse>('/games/preferences'),
  updatePreferences: (body: GamePreferencesPatch, idempotencyKey: string) =>
    request<GamePreferencesResponse>('/games/preferences', {
      method: 'PATCH',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  feed: (limit?: number) =>
    request<GameFeedResponse>('/games/feed', {
      method: 'GET',
      query: limit === undefined ? {} : { limit },
    }),
  sellResultsPreview: (body: GameResultSellRequest) =>
    request<GameResultSellPreviewResponse>('/games/result-actions/sell-to-vault/preview', {
      method: 'POST',
      body,
    }),
  sellResults: (body: GameResultSellRequest, idempotencyKey: string) =>
    request<GameResultSellResultResponse>('/games/result-actions/sell-to-vault', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  upgraderTargets: (body: UpgraderTargetRequest) =>
    request<UpgraderTargetResponse>('/games/upgrader/targets', {
      method: 'POST',
      body,
    }),
  upgraderPreview: (body: UpgradeRequest) =>
    request<UpgradePreviewResponse>('/games/upgrader/preview', {
      method: 'POST',
      body,
    }),
  executeUpgrade: (body: UpgradeRequest, idempotencyKey: string) =>
    request<UpgradeResultResponse>('/games/upgrader/execute', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  battleQuote: (body: BattleRequest) =>
    request<BattleQuoteResponse>('/games/battles/quote', {
      method: 'POST',
      body,
    }),
  executeBattle: (body: BattleRequest, idempotencyKey: string) =>
    request<BattleResultResponse>('/games/battles', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  progression: () => request<GameProgressionResponse>('/games/progression'),
  claimProgression: (
    body: ClaimGameProgressionRequest,
    idempotencyKey: string,
  ) =>
    request<ClaimGameProgressionResponse>('/games/progression/claim', {
      method: 'POST',
      body,
      headers: { [IDEMPOTENCY_HEADER]: idempotencyKey },
    }),
  leaderboards: (params: GameLeaderboardQueryParams) =>
    request<GameLeaderboardResponse>('/games/leaderboards', {
      method: 'GET',
      query: {
        scope: params.scope,
        board: params.board,
        limit: params.limit,
      },
    }),
}
