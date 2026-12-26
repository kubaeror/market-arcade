/** Trade Journal model helpers: builds read-only journal entries from public
 * tape prints and private Quiet Desk history, joins persisted annotations,
 * filters, computes per-tag statistics and renders CSV export. */

import type {
  QuietLedgerEntry,
  TapeEntry,
  TradeJournalAnnotation,
} from '../api/types'
import { centsToPlainDollar } from './format'
import { exportItemName } from './exportSanitize'
import type { SkuNameSource } from './itemNames'

export interface JournalEntryModel {
  id: string
  atMs: number
  venue: string
  sku: string
  /** Catalog-resolved item name when available (never a raw id). */
  itemName: string
  side: 'buy' | 'sell' | 'deal' | 'other'
  qty: number
  priceCents: number | null
  valueCents: number | null
  feeCents: number | null
  pnlCents: number | null
  costCents: number | null
  summary: string
  isPrivate: boolean
}

export interface JournalEntryView extends JournalEntryModel {
  tags: string[]
  note: string
  thesis: string
}

export function buildJournalEntries(
  profileId: string,
  tapeEntries: TapeEntry[],
  quietEntries: QuietLedgerEntry[],
  names?: SkuNameSource,
): JournalEntryModel[] {
  const entries: JournalEntryModel[] = []
  for (const tape of tapeEntries) {
    const isBuy = tape.buyer_id === profileId
    const isSell = tape.seller_id === profileId
    if (!isBuy && !isSell) {
      continue
    }
    const itemName = exportItemName(tape.sku, names)
    entries.push({
      id: `tape-${tape.id}`,
      atMs: tape.world_time_ms,
      venue: tape.venue,
      sku: tape.sku,
      itemName,
      side: isBuy ? 'buy' : 'sell',
      qty: tape.qty,
      priceCents: tape.unit_price_cents,
      valueCents: tape.gross_cents,
      feeCents: tape.fee_cents ?? null,
      pnlCents: null,
      costCents: tape.gross_cents,
      summary: `${isBuy ? 'Bought' : 'Sold'} ${tape.qty} × ${itemName} on ${tape.venue}`,
      isPrivate: false,
    })
  }
  for (const quiet of quietEntries) {
    const stacks = [...quiet.give_stacks, ...quiet.receive_stacks]
    const sku = stacks[0]?.sku ?? quiet.label ?? 'quiet-deal'
    const qty =
      quiet.give_instances.length +
      quiet.receive_instances.length +
      stacks.reduce((total, stack) => total + stack.qty, 0)
    const value = quiet.give_value_cents || quiet.receive_value_cents
    const itemName = stacks[0]?.sku
      ? exportItemName(stacks[0].sku, names)
      : (quiet.label || 'Quiet Desk deal')
    entries.push({
      id: `quiet-${quiet.id}`,
      atMs: quiet.at_ms,
      venue: 'quiet',
      sku,
      itemName,
      side: 'deal',
      qty,
      priceCents: qty > 0 ? Math.round(value / qty) : null,
      valueCents: value,
      feeCents: quiet.cut_cents,
      pnlCents: quiet.realized_pnl_cents,
      costCents: quiet.give_value_cents || null,
      summary: `Quiet Desk deal · ${quiet.label}`,
      isPrivate: true,
    })
  }
  entries.sort((a, b) => b.atMs - a.atMs)
  return entries
}

export function annotationsById(
  annotations: TradeJournalAnnotation[],
): Map<string, TradeJournalAnnotation> {
  return new Map(annotations.map((annotation) => [annotation.entry_id, annotation]))
}

export function annotateEntries(
  entries: JournalEntryModel[],
  annotations: Map<string, TradeJournalAnnotation>,
): JournalEntryView[] {
  return entries.map((entry) => {
    const note = annotations.get(entry.id)
    return {
      ...entry,
      tags: note?.tags ?? [],
      note: note?.note ?? '',
      thesis: note?.thesis ?? '',
    }
  })
}

export type JournalRange = 'all' | '24h' | '7d' | '30d'

export interface JournalFilterState {
  tag?: string
  venue?: string
  search?: string
  range?: JournalRange
  nowMs?: number
}

const RANGE_MS: Record<Exclude<JournalRange, 'all'>, number> = {
  '24h': 86_400_000,
  '7d': 7 * 86_400_000,
  '30d': 30 * 86_400_000,
}

export function filterJournalEntries(
  entries: JournalEntryView[],
  filter: JournalFilterState,
): JournalEntryView[] {
  const needle = (filter.search ?? '').trim().toLowerCase()
  const cutoff =
    filter.range && filter.range !== 'all' && filter.nowMs != null
      ? filter.nowMs - RANGE_MS[filter.range]
      : null
  return entries.filter((entry) => {
    if (filter.venue && filter.venue !== 'all' && entry.venue !== filter.venue) {
      return false
    }
    if (filter.tag && filter.tag !== 'all') {
      if (filter.tag === 'untagged') {
        if (entry.tags.length > 0) {
          return false
        }
      } else if (!entry.tags.some((tag) => tag.toLowerCase() === filter.tag?.toLowerCase())) {
        return false
      }
    }
    if (cutoff != null && entry.atMs < cutoff) {
      return false
    }
    if (needle) {
      const haystack = [
        entry.sku,
        entry.venue,
        entry.summary,
        entry.side,
        ...entry.tags,
        entry.note,
        entry.thesis,
      ]
        .join(' ')
        .toLowerCase()
      if (!haystack.includes(needle)) {
        return false
      }
    }
    return true
  })
}

export interface JournalStats {
  tag: string
  count: number
  resolvedCount: number
  wins: number
  losses: number
  winRateBps: number | null
  pnlCents: number
  costCents: number
  roiBps: number | null
}

function buildStats(tag: string, entries: JournalEntryView[]): JournalStats {
  let resolvedCount = 0
  let wins = 0
  let losses = 0
  let pnlCents = 0
  let costCents = 0
  for (const entry of entries) {
    if (entry.pnlCents == null) {
      continue
    }
    resolvedCount += 1
    pnlCents += entry.pnlCents
    costCents += Math.max(0, entry.costCents ?? 0)
    if (entry.pnlCents > 0) {
      wins += 1
    } else if (entry.pnlCents < 0) {
      losses += 1
    }
  }
  const decided = wins + losses
  return {
    tag,
    count: entries.length,
    resolvedCount,
    wins,
    losses,
    winRateBps: decided > 0 ? Math.round((wins * 10_000) / decided) : null,
    pnlCents,
    costCents,
    roiBps: costCents > 0 ? Math.round((pnlCents * 10_000) / costCents) : null,
  }
}

export function computeJournalStats(entries: JournalEntryView[]): {
  overall: JournalStats
  byTag: JournalStats[]
} {
  const groups = new Map<string, JournalEntryView[]>()
  const untagged: JournalEntryView[] = []
  for (const entry of entries) {
    if (entry.tags.length === 0) {
      untagged.push(entry)
      continue
    }
    for (const rawTag of entry.tags) {
      const key = rawTag.toLowerCase()
      const existing = groups.get(key)
      if (existing) {
        existing.push(entry)
      } else {
        groups.set(key, [entry])
      }
    }
  }
  const byTag = [...groups.entries()]
    .map(([key, taggedEntries]) => buildStats(taggedEntries[0]?.tags.find((tag) => tag.toLowerCase() === key) ?? key, taggedEntries))
    .sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag))
  const overall = buildStats('all entries', entries)
  const untaggedStats = buildStats('untagged', untagged)
  return {
    overall,
    byTag: [...byTag, ...(untagged.length > 0 ? [untaggedStats] : [])],
  }
}

/** Prevents spreadsheet formula injection in user-entered text cells. */
function csvGuardUserText(value: string): string {
  if (/^[=+\-@]/.test(value)) {
    return `'${value}`
  }
  return value
}

function csvEscape(value: string): string {
  if (/[",\n\r]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`
  }
  return value
}

export const JOURNAL_CSV_HEADER = [
  'world_or_event_time_ms',
  'entry_id',
  'venue',
  'item_name',
  'sku',
  'side',
  'qty',
  'price_usd',
  'value_usd',
  'fee_usd',
  'pnl_usd',
  'tags',
  'note',
  'thesis',
] as const

export function journalEntriesToCsv(entries: JournalEntryView[]): string {
  const rows = entries.map((entry) =>
    [
      String(entry.atMs),
      entry.id,
      entry.venue,
      entry.itemName,
      entry.sku,
      entry.side,
      String(entry.qty),
      centsToPlainDollar(entry.priceCents),
      centsToPlainDollar(entry.valueCents),
      centsToPlainDollar(entry.feeCents),
      centsToPlainDollar(entry.pnlCents),
      csvGuardUserText(entry.tags.join('; ')),
      csvGuardUserText(entry.note),
      csvGuardUserText(entry.thesis),
    ]
      .map((cell) => csvEscape(cell))
      .join(','),
  )
  return [JOURNAL_CSV_HEADER.join(','), ...rows].join('\r\n')
}
