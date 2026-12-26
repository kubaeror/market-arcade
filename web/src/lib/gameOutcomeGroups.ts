/**
 * Shared SKU grouping for game outcomes and result-screen references (§7.3).
 *
 * Group key = SKU, consistent with Inventory/Trade/Vault grouping. Outcomes
 * remain the exact server refs; grouping is presentation/action shaping only.
 */
import type { GameAutoSellResult } from '../api/games'
import type { FloatRangeMicro } from './grouping'
import { itemDisplayName } from './skuDisplay'

export interface GameOutcomeNameEntry {
  name: string
  image?: string
}

export interface GameOutcomeGroupInput {
  kind?: string | null
  item_id?: string | null
  sku: string
  display_name?: string | null
  estimated_value_cents?: number | null
  roll_bps?: number | null
  float_micro?: number | null
  pattern_tier?: string | null
  pattern_seed?: number | null
}

export interface GameOutcomeGroup<T extends GameOutcomeGroupInput> {
  sku: string
  displayName: string
  image?: string
  count: number
  qty: number
  totalEstimatedValueCents: number
  minValueCents: number
  maxValueCents: number
  hasUnique: boolean
  floatRangeMicro: FloatRangeMicro | null
  outcomes: T[]
}

export interface GroupGameOutcomesOptions {
  lookup?: ReadonlyMap<string, GameOutcomeNameEntry>
  nameForSku?: (sku: string) => string | undefined
}

function finiteNumber(value: number | null | undefined): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null
}

/** Groups outcomes by SKU in first-seen order with count, total estimated
 * value, unique float range and the exact individual outcome refs. */
export function groupGameOutcomes<T extends GameOutcomeGroupInput>(
  outcomes: T[],
  options: GroupGameOutcomesOptions = {},
): GameOutcomeGroup<T>[] {
  const grouped = new Map<string, T[]>()
  for (const outcome of outcomes) {
    const key = outcome.sku || outcome.item_id || ''
    const existing = grouped.get(key)
    if (existing) {
      existing.push(outcome)
    } else {
      grouped.set(key, [outcome])
    }
  }
  const groups: GameOutcomeGroup<T>[] = []
  for (const [sku, entries] of grouped.entries()) {
    const first = entries[0]
    const resolved = options.lookup?.get(sku)
    const displayName = itemDisplayName({
      display_name: first.display_name,
      name: options.nameForSku?.(sku) ?? resolved?.name,
      sku,
    })
    let totalEstimatedValueCents = 0
    let minValueCents: number | null = null
    let maxValueCents: number | null = null
    let minFloat: number | null = null
    let maxFloat: number | null = null
    let hasUnique = false
    for (const entry of entries) {
      const value = finiteNumber(entry.estimated_value_cents) ?? 0
      totalEstimatedValueCents += value
      minValueCents = minValueCents == null ? value : Math.min(minValueCents, value)
      maxValueCents = maxValueCents == null ? value : Math.max(maxValueCents, value)
      const floatMicro =
        entry.kind === 'stack' ? null : finiteNumber(entry.float_micro)
      if (entry.kind === 'instance' || floatMicro != null) {
        hasUnique = true
      }
      if (floatMicro != null) {
        minFloat = minFloat == null ? floatMicro : Math.min(minFloat, floatMicro)
        maxFloat = maxFloat == null ? floatMicro : Math.max(maxFloat, floatMicro)
      }
    }
    groups.push({
      sku,
      displayName,
      image: resolved?.image,
      count: entries.length,
      qty: entries.length,
      totalEstimatedValueCents,
      minValueCents: minValueCents ?? 0,
      maxValueCents: maxValueCents ?? 0,
      hasUnique,
      floatRangeMicro:
        minFloat != null && maxFloat != null
          ? { minMicro: minFloat, maxMicro: maxFloat }
          : null,
      outcomes: entries,
    })
  }
  return groups
}

/**
 * Removes outcome refs covered by the server's opt-in `auto_sell.sold_groups`
 * summary so result actions only target remaining sellable refs. Server
 * summaries are grouped by SKU/qty; outcomes are removed deterministically in
 * order up to the sold quantity for each SKU.
 */
export function remainingOutcomesAfterAutoSell<T extends { sku: string }>(
  outcomes: T[],
  autoSell?: GameAutoSellResult | null,
): T[] {
  if (!autoSell || autoSell.sold_groups.length === 0 || outcomes.length === 0) {
    return outcomes
  }
  const soldBySku = new Map<string, number>()
  for (const group of autoSell.sold_groups) {
    if (group.qty <= 0) {
      continue
    }
    soldBySku.set(group.sku, (soldBySku.get(group.sku) ?? 0) + group.qty)
  }
  if (soldBySku.size === 0) {
    return outcomes
  }
  const remainingSold = new Map(soldBySku)
  const remaining: T[] = []
  for (const outcome of outcomes) {
    const sold = remainingSold.get(outcome.sku) ?? 0
    if (sold > 0) {
      remainingSold.set(outcome.sku, sold - 1)
      continue
    }
    remaining.push(outcome)
  }
  return remaining
}
