// Analyst desk, public agent profiles and realism overview DTOs.

import type { AgentCareerEvent, AgentRebrandRecord } from './core'
import type { ConsensusSnapshot } from './market'
import type { PredictionDepthView } from './predictions'
import type { NpcChallengeView, NpcRivalryView } from './rivals'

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
