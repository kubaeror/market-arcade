/**
 * Pure helpers for the Inventory -> Market bulk listing modal (§7.1).
 *
 * Grouping/selection shaping only: the server basket preview/execute endpoints
 * remain authoritative for prices, fees, locks and per-leg results.
 */

import type { BasketLeg, InventoryItem, OrderPreview } from '../api/types'
import { formatQty } from './format'
import { isAvailableForMarket, isListedOrEscrowed, lockBlockedReason } from './locks'
import { itemDisplayName } from './skuDisplay'
import { NON_TRADABLE_REASON, isItemTradable } from './tradability'

/** Existing Market basket cap (engine `default_max_basket_legs`). */
export const MAX_BULK_LIST_LEGS = 10

export interface BulkListingRow {
  sku: string
  displayName: string
  name: string
  image: string
  rarityColor: string
  kind: 'instance' | 'stack'
  qty: number
  count: number
  instanceIds: string[]
  entries: InventoryItem[]
}

export interface BulkListingExcluded {
  sku: string
  name: string
  count: number
  reason: string
}

export interface BulkListingModel {
  rows: BulkListingRow[]
  excluded: BulkListingExcluded[]
}

function excludedReason(entry: InventoryItem, nowMs: number): string | null {
  if (!isItemTradable(entry)) {
    return NON_TRADABLE_REASON
  }
  if (!isAvailableForMarket(entry, nowMs)) {
    if (isListedOrEscrowed(entry)) {
      return 'Listed in an open order.'
    }
    return lockBlockedReason(entry, 'market', nowMs) ?? 'Locked on Market.'
  }
  return null
}

function entryDisplayName(entry: InventoryItem): string {
  return itemDisplayName({
    name: entry.name,
    base_name: entry.base_name,
    base_id: entry.base_id,
    sku: entry.sku,
  })
}

/**
 * Groups selected inventory entries by SKU into one limit-order row each,
 * reporting locked/non-tradable entries that are excluded instead of listed.
 */
export function buildBulkListingModel(
  entries: InventoryItem[],
  nowMs = 0,
): BulkListingModel {
  const includedBySku = new Map<string, InventoryItem[]>()
  const excludedBySkuReason = new Map<string, BulkListingExcluded>()

  for (const entry of entries) {
    const reason = excludedReason(entry, nowMs)
    if (reason != null) {
      const key = `${entry.sku}:${reason}`
      const existing = excludedBySkuReason.get(key)
      if (existing) {
        existing.count += 1
      } else {
        excludedBySkuReason.set(key, {
          sku: entry.sku,
          name: entryDisplayName(entry),
          count: 1,
          reason,
        })
      }
      continue
    }
    const group = includedBySku.get(entry.sku)
    if (group) {
      group.push(entry)
    } else {
      includedBySku.set(entry.sku, [entry])
    }
  }

  const rows: BulkListingRow[] = []
  for (const [sku, groupEntries] of includedBySku.entries()) {
    const first = groupEntries[0]
    const isStack = groupEntries.every((entry) => entry.kind === 'stack')
    const count = groupEntries.length
    const qty = isStack
      ? groupEntries.reduce((sum, entry) => sum + Math.max(0, Math.floor(entry.qty)), 0)
      : count
    const instanceIds = isStack
      ? []
      : groupEntries.map((entry) => entry.instance_id ?? entry.id)
    rows.push({
      sku,
      displayName: entryDisplayName(first),
      name: first.name,
      image: first.image,
      rarityColor: first.rarity_color,
      kind: isStack ? 'stack' : 'instance',
      qty,
      count,
      instanceIds,
      entries: groupEntries,
    })
  }

  return { rows, excluded: [...excludedBySkuReason.values()] }
}

/** One limit sell basket leg for a SKU group with its exact qty/instance ids. */
export function buildBulkListingLeg(row: BulkListingRow, priceCents: number): BasketLeg {
  const leg: BasketLeg = {
    kind: 'limit',
    side: 'sell',
    sku: row.sku,
    price_cents: priceCents,
    qty: row.qty,
  }
  if (row.kind === 'instance' && row.instanceIds.length > 0) {
    leg.instance_ids = [...row.instanceIds]
  }
  return leg
}

/**
 * Server-derived net proceeds for immediate simulated fills after seller
 * fees (mirrors engine `OrderPreview::net_proceeds_cents` and basket totals).
 * Resting quantity notional is gross before future fill fees and is shown
 * separately by the UI.
 */
export function bulkListingProceedsCents(preview: OrderPreview | null | undefined): number | null {
  if (!preview || preview.side !== 'sell') {
    return null
  }
  return preview.net_proceeds_cents
}

/** Splits ordered rows into server basket batches (max 10 legs each). */
export function chunkBulkListing<T>(items: T[], maxLegs = MAX_BULK_LIST_LEGS): T[][] {
  const size = Math.max(1, Math.floor(maxLegs))
  const chunks: T[][] = []
  for (let index = 0; index < items.length; index += size) {
    chunks.push(items.slice(index, index + size))
  }
  return chunks
}

/** Human summary of excluded selection entries for the modal note. */
export function describeExcludedBulkListing(excluded: BulkListingExcluded[]): string {
  const total = excluded.reduce((sum, entry) => sum + entry.count, 0)
  if (total === 0) {
    return ''
  }
  const details = excluded
    .map(
      (entry) =>
        `${entry.name}${entry.count > 1 ? ` ×${formatQty(entry.count)}` : ''} (${entry.reason})`,
    )
    .join(' · ')
  return `${formatQty(total)} selected item${total === 1 ? '' : 's'} excluded from Market listing: ${details}`
}
