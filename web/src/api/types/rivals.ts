// Rivals, challenges, league and leaderboard DTOs.

import type { TapeEntry } from './market'
import type { GazetteLeagueTable } from './news'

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
