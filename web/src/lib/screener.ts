/** Screener query model: row building, AND/OR condition evaluation, saved
 * screens and in-app alert detection. Pure client-side read layer — no
 * server economic rules are duplicated here. */

import type {
  ConsensusSnapshot,
  MarketItemSummary,
  ScreenerRowData,
  VaultIntakeResponse,
} from '../api/types'
import { STORAGE_KEYS } from './storage'

export type ScreenerRow = ScreenerRowData

export function buildScreenerRows(
  marketItems: MarketItemSummary[],
  consensus: ConsensusSnapshot[],
  intake?: VaultIntakeResponse | null,
): ScreenerRow[] {
  const consensusBySku = new Map(consensus.map((row) => [row.sku, row]))
  const intakeBySku = new Map((intake?.items ?? []).map((row) => [row.sku, row]))
  return marketItems.map((item) => {
    const c = consensusBySku.get(item.sku)
    const i = intakeBySku.get(item.sku)
    return {
      sku: item.sku,
      name: item.name,
      image: item.image,
      category: item.category,
      category_name: item.category_name,
      rarity: item.rarity,
      rarity_name: item.rarity_name,
      rarity_color: item.rarity_color,
      price_cents: item.best_ask_cents ?? item.reference_price_cents,
      reference_price_cents: item.reference_price_cents,
      fvm_cents: item.fvm_cents,
      discount_vs_reference_bps: item.discount_vs_reference_bps,
      spread_bps: item.spread_bps,
      change_24h_bps: item.change_24h_bps,
      change_7d_bps: item.change_7d_bps,
      volume_24h_gross_cents: item.volume_24h_gross_cents,
      demand_label: item.demand?.label ?? 'steady',
      demand_score_bps: item.demand?.score_bps ?? 10_000,
      confidence_bps: item.confidence_bps,
      intake_state: i?.intake_state ?? 'unknown',
      vault_demand_label: i?.demand_label ?? null,
      consensus_median_target_cents: c?.median_target_cents ?? null,
      consensus_expected_change_bps: c?.expected_change_bps ?? null,
      consensus_bullish_bps: c?.bullish_bps ?? null,
      consensus_confidence_bps: c?.confidence_bps ?? null,
      consensus_low_target_cents: c?.low_target_cents ?? null,
      consensus_high_target_cents: c?.high_target_cents ?? null,
    }
  })
}

export type ScreenerColumnId =
  | 'price'
  | 'vs_reference'
  | 'spread'
  | 'intake'
  | 'change_24h'
  | 'change_7d'
  | 'volume'
  | 'demand'
  | 'consensus_target'
  | 'consensus_expected'
  | 'consensus_bullish'
  | 'consensus_confidence'
  | 'confidence'
  | 'fvm'

export interface ScreenerColumnDef {
  id: ScreenerColumnId
  label: string
  hint: string
  numeric?: boolean
}

export const SCREENER_COLUMNS: ScreenerColumnDef[] = [
  { id: 'price', label: 'Price', hint: 'Best ask or reference price', numeric: true },
  { id: 'vs_reference', label: 'vs Reference', hint: 'Discount to Steam reference', numeric: true },
  { id: 'spread', label: 'Spread', hint: 'Best bid/ask spread', numeric: true },
  { id: 'fvm', label: 'FVM', hint: 'Fair value mark', numeric: true },
  { id: 'change_24h', label: '24h', hint: '24h price change', numeric: true },
  { id: 'change_7d', label: '7D', hint: '7-day price change', numeric: true },
  { id: 'volume', label: 'Volume 24h', hint: '24h gross volume', numeric: true },
  { id: 'demand', label: 'Demand', hint: 'Live meta demand label', numeric: false },
  { id: 'intake', label: 'Vault intake', hint: 'VAULT730 intake state', numeric: false },
  { id: 'consensus_target', label: 'Median target', hint: '7-day analyst consensus median', numeric: true },
  { id: 'consensus_expected', label: 'Consensus', hint: 'Expected change vs current', numeric: true },
  { id: 'consensus_bullish', label: 'Bullish', hint: 'Share of bullish analysts', numeric: true },
  { id: 'consensus_confidence', label: 'Cons. conf.', hint: 'Analyst confidence', numeric: true },
  { id: 'confidence', label: 'Price conf.', hint: 'FVM confidence', numeric: true },
]

export const DEFAULT_SCREENER_COLUMNS: ScreenerColumnId[] = [
  'price',
  'vs_reference',
  'spread',
  'change_24h',
  'volume',
  'demand',
  'intake',
  'consensus_expected',
]

export type ScreenerFieldId =
  | 'price_cents'
  | 'discount_vs_reference_bps'
  | 'spread_bps'
  | 'change_24h_bps'
  | 'change_7d_bps'
  | 'volume_24h_gross_cents'
  | 'demand_score_bps'
  | 'intake_state'
  | 'demand_label'
  | 'consensus_expected_change_bps'
  | 'consensus_bullish_bps'
  | 'consensus_confidence_bps'
  | 'confidence_bps'
  | 'category'
  | 'rarity'

export interface ScreenerFieldDef {
  id: ScreenerFieldId
  label: string
  kind: 'number' | 'text'
  unit?: string
}

export const SCREENER_FIELDS: ScreenerFieldDef[] = [
  { id: 'discount_vs_reference_bps', label: 'Discount vs reference', kind: 'number', unit: 'bps' },
  { id: 'spread_bps', label: 'Spread', kind: 'number', unit: 'bps' },
  { id: 'change_24h_bps', label: '24h change', kind: 'number', unit: 'bps' },
  { id: 'change_7d_bps', label: '7D change', kind: 'number', unit: 'bps' },
  { id: 'price_cents', label: 'Price', kind: 'number', unit: 'cents' },
  { id: 'volume_24h_gross_cents', label: '24h volume', kind: 'number', unit: 'cents' },
  { id: 'demand_score_bps', label: 'Demand score', kind: 'number', unit: 'bps' },
  { id: 'consensus_expected_change_bps', label: 'Consensus expected change', kind: 'number', unit: 'bps' },
  { id: 'consensus_bullish_bps', label: 'Consensus bullish', kind: 'number', unit: 'bps' },
  { id: 'consensus_confidence_bps', label: 'Consensus confidence', kind: 'number', unit: 'bps' },
  { id: 'confidence_bps', label: 'Price confidence', kind: 'number', unit: 'bps' },
  { id: 'intake_state', label: 'Vault intake state', kind: 'text' },
  { id: 'demand_label', label: 'Demand label', kind: 'text' },
  { id: 'category', label: 'Category', kind: 'text' },
  { id: 'rarity', label: 'Rarity', kind: 'text' },
]

export type ScreenerOperator = 'gte' | 'lte' | 'eq' | 'neq' | 'contains'

export const SCREENER_OPERATORS: Array<{ id: ScreenerOperator; label: string }> = [
  { id: 'gte', label: '≥' },
  { id: 'lte', label: '≤' },
  { id: 'eq', label: '=' },
  { id: 'neq', label: '≠' },
  { id: 'contains', label: 'contains' },
]

export interface ScreenerCondition {
  id: string
  field: ScreenerFieldId
  op: ScreenerOperator
  value: string
}

export type ScreenerLogic = 'and' | 'or'

export interface ScreenerConfig {
  logic: ScreenerLogic
  conditions: ScreenerCondition[]
  columns: ScreenerColumnId[]
}

export interface SavedScreen {
  id: string
  name: string
  config: ScreenerConfig
  alertEnabled: boolean
  createdAt: number
  updatedAt: number
}

export function defaultScreenerConfig(): ScreenerConfig {
  return {
    logic: 'and',
    conditions: [],
    columns: [...DEFAULT_SCREENER_COLUMNS],
  }
}

function fieldKind(field: ScreenerFieldId): 'number' | 'text' {
  return SCREENER_FIELDS.find((def) => def.id === field)?.kind ?? 'text'
}

export function evaluateCondition(row: ScreenerRow, condition: ScreenerCondition): boolean {
  const raw = row[condition.field as keyof ScreenerRow]
  if (fieldKind(condition.field) === 'number') {
    const target = Number(condition.value)
    if (!Number.isFinite(target) || raw == null || typeof raw !== 'number') {
      return false
    }
    switch (condition.op) {
      case 'gte':
        return raw >= target
      case 'lte':
        return raw <= target
      case 'eq':
        return raw === target
      case 'neq':
        return raw !== target
      case 'contains':
        return String(raw).includes(condition.value.trim())
      default:
        return false
    }
  }
  const text = String(raw ?? '').toLowerCase()
  const needle = condition.value.trim().toLowerCase()
  if (!needle) {
    return true
  }
  switch (condition.op) {
    case 'eq':
      return text === needle
    case 'neq':
      return text !== needle
    case 'contains':
      return text.includes(needle)
    default:
      return false
  }
}

export function evaluateScreen(rows: ScreenerRow[], config: ScreenerConfig): ScreenerRow[] {
  const valid = config.conditions.filter((condition) => condition.value.trim() !== '')
  if (valid.length === 0) {
    return rows
  }
  return rows.filter((row) => {
    const results = valid.map((condition) => evaluateCondition(row, condition))
    return config.logic === 'and' ? results.every(Boolean) : results.some(Boolean)
  })
}

export function matchedSkus(rows: ScreenerRow[], config: ScreenerConfig): Set<string> {
  return new Set(evaluateScreen(rows, config).map((row) => row.sku))
}

export interface ScreenAlert {
  screenId: string
  screenName: string
  newSkus: string[]
}

export interface AlertState {
  seenByScreen: Record<string, string[]>
}

/** Extracts matching SKU lists from server screen summaries, skipping entries
 * whose `skus` field is absent (disabled screens or placeholder responses) or
 * truncated (`skus_truncated: true`) so partial lists cannot overwrite
 * persisted seen state or emit false new-match alerts. */
export function screenMatchesFromResults<
  T extends { id: string; skus?: string[]; skus_truncated?: boolean },
>(results: readonly T[]): Record<string, string[]> {
  const matches: Record<string, string[]> = {}
  for (const result of results) {
    if (result.skus !== undefined && result.skus_truncated !== true) {
      matches[result.id] = result.skus
    }
  }
  return matches
}

/** Detects newly matching SKUs for alert-enabled screens and returns the
 * next seen-state (bounded to currently matched SKUs per screen). */
export function computeScreenAlertsFromMatches(
  matchesByScreen: Record<string, string[] | undefined>,
  screens: SavedScreen[],
  state: AlertState,
): { alerts: ScreenAlert[]; nextState: AlertState } {
  const nextSeen: Record<string, string[]> = {}
  const alerts: ScreenAlert[] = []
  for (const screen of screens) {
    if (!screen.alertEnabled) {
      if (state.seenByScreen[screen.id]) {
        nextSeen[screen.id] = state.seenByScreen[screen.id]
      }
      continue
    }
    if (!Object.prototype.hasOwnProperty.call(matchesByScreen, screen.id)) {
      if (state.seenByScreen[screen.id]) {
        nextSeen[screen.id] = state.seenByScreen[screen.id]
      }
      continue
    }
    const matched = matchesByScreen[screen.id] ?? []
    const previous = new Set(state.seenByScreen[screen.id] ?? [])
    const newSkus = matched.filter((sku) => !previous.has(sku))
    if (newSkus.length > 0 && Object.prototype.hasOwnProperty.call(state.seenByScreen, screen.id)) {
      alerts.push({ screenId: screen.id, screenName: screen.name, newSkus })
    }
    nextSeen[screen.id] = matched
  }
  return { alerts, nextState: { seenByScreen: nextSeen } }
}

/** Client-side variant used by pure row-building helpers/tests. */
export function computeScreenAlerts(
  rows: ScreenerRow[],
  screens: SavedScreen[],
  state: AlertState,
): { alerts: ScreenAlert[]; nextState: AlertState } {
  const matches: Record<string, string[]> = {}
  for (const screen of screens) {
    if (screen.alertEnabled) {
      matches[screen.id] = [...matchedSkus(rows, screen.config)]
    }
  }
  return computeScreenAlertsFromMatches(matches, screens, state)
}

export function screensStorageKey(profileId: string): string {
  return STORAGE_KEYS.screenerScreens(profileId)
}

export function alertsStorageKey(profileId: string): string {
  return STORAGE_KEYS.screenerAlerts(profileId)
}
