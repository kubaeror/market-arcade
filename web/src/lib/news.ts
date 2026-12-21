/** Newsroom/Tape/Gazette display helpers: tab parsing, venue colors, plain
 * text paragraph splitting (never HTML), time ranges and category labels. */

import type { BadgeTone } from '../components/ui/Badge'
import type { MarketItemSummary } from '../api/types'

export type NewsTab = 'front' | 'tape' | 'gazette' | 'wires' | 'calendar'

export const NEWS_TABS: Array<{ id: NewsTab; label: string }> = [
  { id: 'front', label: 'Front page' },
  { id: 'tape', label: 'Tape' },
  { id: 'gazette', label: 'Gazette' },
  { id: 'wires', label: 'Wires' },
  { id: 'calendar', label: 'Calendar' },
]

export function parseNewsTab(raw: string | null | undefined): NewsTab {
  const value = (raw ?? '').toLowerCase()
  return NEWS_TABS.some((tab) => tab.id === value) ? (value as NewsTab) : 'front'
}

export const VENUE_LABEL: Record<string, string> = {
  market: 'MARKET',
  vault_retail: 'VAULT',
  vault_buyback: 'BUYBACK',
  exchange: 'EXCHANGE',
  wanted: 'WANTED',
  otc: 'OTC',
  bundle: 'BUNDLE',
  auction: 'AUCTION',
  liquidation: 'LIQUIDATION',
  quiet: 'QUIET',
}

export const VENUE_TONE: Record<string, BadgeTone> = {
  market: 'lavender-dim',
  vault_retail: 'lavender',
  vault_buyback: 'lavender',
  exchange: 'info',
  wanted: 'info',
  otc: 'info',
  bundle: 'neutral',
  auction: 'warn',
  liquidation: 'loss',
  quiet: 'neutral',
}

export const NEWS_CATEGORY_LABEL: Record<string, string> = {
  market: 'Market',
  updates: 'Updates',
  rumours: 'Rumour',
  rumors: 'Rumour',
  whale_watch: 'Whale Watch',
  vault: 'VAULT730',
  quiet_desk: 'Quiet Desk',
  armory: 'Armory',
  event: 'Event',
}

export function newsCategoryLabel(category: string): string {
  return NEWS_CATEGORY_LABEL[category.toLowerCase()] ?? category
}

export function newsCategoryTone(category: string): BadgeTone {
  switch (category.toLowerCase()) {
    case 'market':
      return 'lavender-dim'
    case 'vault':
      return 'lavender'
    case 'rumours':
    case 'rumors':
      return 'warn'
    case 'whale_watch':
      return 'info'
    case 'quiet_desk':
      return 'neutral'
    case 'armory':
      return 'profit'
    default:
      return 'neutral'
  }
}

/** Splits plain-text article body into paragraphs (never parses HTML). */
export function splitPlainTextParagraphs(text: string): string[] {
  return text
    .replace(/\r\n/g, '\n')
    .split(/\n{2,}|\n/)
    .map((part) => part.trim())
    .filter(Boolean)
}

export type TapeTimeRange = 'all' | '1h' | '6h' | '12h' | '1d' | '7d'

export const TAPE_TIME_RANGES: Array<{ id: TapeTimeRange; label: string }> = [
  { id: 'all', label: 'All time' },
  { id: '1h', label: 'Last 1h' },
  { id: '6h', label: 'Last 6h' },
  { id: '12h', label: 'Last 12h' },
  { id: '1d', label: 'Last 24h' },
  { id: '7d', label: 'Last 7d' },
]

const TIME_RANGE_MS: Record<Exclude<TapeTimeRange, 'all'>, number> = {
  '1h': 3_600_000,
  '6h': 6 * 3_600_000,
  '12h': 12 * 3_600_000,
  '1d': 86_400_000,
  '7d': 7 * 86_400_000,
}

export function tapeTimeRangeFromMs(range: TapeTimeRange, nowMs: number): number | undefined {
  if (range === 'all') {
    return undefined
  }
  return Math.max(0, nowMs - TIME_RANGE_MS[range])
}

export const WIRE_CHANNELS = [
  { id: 'unboxing_wire', label: 'Unboxing Wire', tone: 'lavender' as BadgeTone },
  { id: 'armory_wire', label: 'Armory Wire', tone: 'lavender-dim' as BadgeTone },
  { id: 'liquidation_wire', label: 'Liquidation Wire', tone: 'loss' as BadgeTone },
  { id: 'market_wire', label: 'Market Wire', tone: 'info' as BadgeTone },
] as const

export function topMovers(items: MarketItemSummary[], limit = 6): {
  gainers: MarketItemSummary[]
  losers: MarketItemSummary[]
} {
  const withChange = items.filter((item) => item.change_24h_bps != null)
  const sorted = [...withChange].sort(
    (a, b) => (b.change_24h_bps ?? 0) - (a.change_24h_bps ?? 0),
  )
  const gainers = sorted.filter((item) => (item.change_24h_bps ?? 0) > 0).slice(0, limit)
  const losers = sorted
    .filter((item) => (item.change_24h_bps ?? 0) < 0)
    .reverse()
    .slice(0, limit)
  return { gainers, losers }
}

export function credibilityLabel(tier: string | null | undefined): string {
  if (!tier) {
    return 'Unrated'
  }
  return tier.charAt(0).toUpperCase() + tier.slice(1)
}

export function credibilityTone(tier: string | null | undefined): BadgeTone {
  switch ((tier ?? '').toLowerCase()) {
    case 'high':
      return 'profit'
    case 'medium':
      return 'warn'
    default:
      return 'loss'
  }
}
