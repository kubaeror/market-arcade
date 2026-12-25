/** Inventory selection helpers shared by Exchange, Wanted, Quiet and Lot House. */

import type { InventoryItem, StackLine } from '../api/types'
import { isAvailableForNonMarket } from './locks'
import { isItemTradable } from './tradability'

export interface ItemSelection {
  instances: string[]
  stacks: StackLine[]
}

export function isInventoryAvailable(item: InventoryItem): boolean {
  // Secondary venue pickers (Quiet, Lots, Wanted, Trade/Shop give) are
  // Platform 2: only a Vault/Trade lock, listing or escrow blocks selection.
  return isAvailableForNonMarket(item)
}

export function filterInventoryItems(items: InventoryItem[], query: string): InventoryItem[] {
  const needle = query.trim().toLowerCase()
  if (!needle) {
    return items
  }
  return items.filter((item) =>
    [item.name, item.base_name, item.sku, item.category_name, item.collection_name ?? '', item.wear_name ?? '']
      .join(' ')
      .toLowerCase()
      .includes(needle),
  )
}

export function selectionUnitCount(selection: ItemSelection): number {
  return selection.instances.length + selection.stacks.reduce((total, line) => total + line.qty, 0)
}

export function toggleSelectionInstance(selection: ItemSelection, instanceId: string): ItemSelection {
  const exists = selection.instances.includes(instanceId)
  return {
    ...selection,
    instances: exists
      ? selection.instances.filter((id) => id !== instanceId)
      : [...selection.instances, instanceId],
  }
}

export function setSelectionStackQty(
  selection: ItemSelection,
  sku: string,
  qty: number,
  maxQty: number,
): ItemSelection {
  const safeQty = Math.max(0, Math.min(maxQty, Math.floor(qty)))
  const rest = selection.stacks.filter((line) => line.sku !== sku)
  return {
    ...selection,
    stacks: safeQty > 0 ? [...rest, { sku, qty: safeQty }] : rest,
  }
}

export function clearSelection(): ItemSelection {
  return { instances: [], stacks: [] }
}

/**
 * Normalizes inventory rows for pickers: merges stack rows sharing a SKU into
 * one selectable line (summing quantities) and de-duplicates instances.
 */
export function normalizeSelectableInventory(items: InventoryItem[]): InventoryItem[] {
  const stacks = new Map<string, InventoryItem>()
  const result: InventoryItem[] = []
  for (const item of items) {
    if (!isInventoryAvailable(item) || !isItemTradable(item)) {
      continue
    }
    if (item.kind === 'stack') {
      const existing = stacks.get(item.sku)
      if (existing) {
        stacks.set(item.sku, { ...existing, qty: existing.qty + item.qty })
      } else {
        const copy = { ...item }
        stacks.set(item.sku, copy)
        result.push(copy)
      }
    } else {
      result.push(item)
    }
  }
  for (const [sku, merged] of stacks) {
    const index = result.findIndex((item) => item.kind === 'stack' && item.sku === sku)
    if (index >= 0) {
      result[index] = merged
    }
  }
  return result
}
