/**
 * Shared "select all eligible" shaping for inventory pickers (§6.5).
 *
 * Builds an exact ItemSelection from whole eligible SKU groups (reusing the
 * T16 `groupBySku`/`selectGroupSubset` helpers) while respecting optional
 * unit and position caps. Locked/listed/escrowed and non-tradable entries are
 * never selected; the server stays authoritative for execution.
 */

import type { InventoryItem, StackLine } from '../api/types'
import {
  groupBySku,
  ownedItemRef,
  selectGroupSubset,
  type GroupSelectionMode,
} from './grouping'
import type { ItemSelection } from './items'
import { isItemTradable } from './tradability'

/** Scope-aware Select all label: `Select all` unfiltered, `Select all visible` when filtered/searched. */
export function selectAllScopeLabel(filtered: boolean): string {
  return filtered ? 'Select all visible' : 'Select all'
}

export interface SelectAllEligibleOptions {
  mode?: GroupSelectionMode
  /** Cap on selected units (stack quantity counts per unit). */
  maxUnits?: number | null
  /** Cap on selected positions (unique instances + stack lines). */
  maxPositions?: number | null
  nowMs?: number
  /** Additional per-item eligibility filter (e.g. Upgrader exclusions). */
  isEligible?: (item: InventoryItem) => boolean
}

export function selectAllEligibleInventory(
  items: InventoryItem[],
  options: SelectAllEligibleOptions = {},
): ItemSelection {
  const { mode = 'give', maxUnits, maxPositions, nowMs, isEligible } = options
  const eligibleItems = items.filter(
    (item) => isItemTradable(item) && (isEligible ? isEligible(item) : true),
  )
  const groups = groupBySku(eligibleItems, { nowMs })
  const unitCap = maxUnits != null && Number.isFinite(maxUnits) ? Math.max(0, Math.floor(maxUnits)) : Infinity
  const positionCap =
    maxPositions != null && Number.isFinite(maxPositions) ? Math.max(0, Math.floor(maxPositions)) : Infinity

  const instances: string[] = []
  const seenInstances = new Set<string>()
  const stackQty = new Map<string, number>()
  let units = 0
  let positions = 0

  for (const group of groups) {
    if (units >= unitCap || positions >= positionCap) {
      break
    }
    const full = selectGroupSubset(group, group.qty, mode, { nowMs })
    if (full.qty <= 0) {
      continue
    }
    const allowedUnits = Math.min(full.qty, unitCap - units)
    if (allowedUnits <= 0) {
      break
    }
    const subset = selectGroupSubset(group, allowedUnits, mode, { nowMs })
    const remainingPositions = positionCap - positions
    const selectedInstances = subset.instances.slice(0, remainingPositions)
    const stackBudget = remainingPositions - selectedInstances.length
    const selectedStacks = stackBudget > 0 ? subset.stacks.slice(0, stackBudget) : []

    let addedUnits = 0
    for (const item of selectedInstances) {
      const ref = ownedItemRef(item)
      if (!ref || seenInstances.has(ref)) {
        continue
      }
      seenInstances.add(ref)
      instances.push(ref)
      addedUnits += 1
    }
    for (const entry of selectedStacks) {
      const qty = Math.max(0, Math.floor(entry.qty))
      if (qty <= 0) {
        continue
      }
      const existing = stackQty.get(entry.sku) ?? 0
      if (existing === 0) {
        positions += 1
      }
      stackQty.set(entry.sku, existing + qty)
      addedUnits += qty
    }
    positions += selectedInstances.length
    units += addedUnits
  }

  const stacks: StackLine[] = []
  for (const [sku, qty] of stackQty.entries()) {
    if (qty > 0) {
      stacks.push({ sku, qty })
    }
  }
  return { instances, stacks }
}

/** Sums FVM/unit value of selected instances and stack quantities for picker readouts. */
export function selectionValueCents(
  selection: ItemSelection,
  items: InventoryItem[],
): number {
  const instanceValues = new Map<string, number>()
  const stackValues = new Map<string, number>()
  for (const item of items) {
    const unitValue = Math.max(0, Math.round(item.unit_value_cents ?? 0))
    if (item.kind === 'stack') {
      if (!stackValues.has(item.sku)) {
        stackValues.set(item.sku, unitValue)
      }
    } else {
      instanceValues.set(item.instance_id ?? item.id, unitValue)
    }
  }
  let total = 0
  for (const id of selection.instances) {
    total += instanceValues.get(id) ?? 0
  }
  for (const line of selection.stacks) {
    total += (stackValues.get(line.sku) ?? 0) * line.qty
  }
  return total
}
