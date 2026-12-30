// Newsroom, wires and Gazette DTOs.

import type { IndexSummary, KnownEvent } from './core'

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
