/**
 * Shared SKU grouping and deterministic group-selection helpers (§6.1).
 *
 * Group key = SKU (base item + wear + edition), so identical unique instances
 * collapse into one group while stackables keep their stack quantity. These
 * helpers are pure presentation/selection shaping: the server always receives
 * exact instance ids or `{ sku, qty }` stack lines and stays authoritative for
 * prices, locks, quotas and settlement.
 */

import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedOnAnyPlatform,
} from './locks'
import { itemDisplayName } from './skuDisplay'
import { isItemTradable } from './tradability'

export type GroupKey = string

/** Minimal owned-item shape; InventoryItem and trade inventory items satisfy it. */
export interface OwnedItem {
  sku: string
  id?: string | null
  instance_id?: string | null
  stack_id?: string | null
  kind?: string | null
  qty?: number | null
  name?: string | null
  base_name?: string | null
  base_id?: string | null
  display_name?: string | null
  unit_value_cents?: number | null
  value_cents?: number | null
  fvm_cents?: number | null
  partner_value_cents?: number | null
  ask_price_cents?: number | null
  unit_ask_cents?: number | null
  price_cents?: number | null
  unit_price_cents?: number | null
  buyback_cents?: number | null
  unit_buyback_cents?: number | null
  buyback_value_cents?: number | null
  float_micro?: number | null
  floatless?: boolean
  locked?: boolean | null
  locked_market?: boolean | null
  locked_non_market?: boolean | null
  lock_scope?: string | null
  lock_kind?: string | null
  unlock_at_ms?: number | null
  status?: string | null
  escrow_order_id?: string | null
  tradable?: boolean
}

export interface FloatRangeMicro {
  minMicro: number
  maxMicro: number
}

export interface ItemGroup<T extends OwnedItem> {
  sku: GroupKey
  displayName: string
  /** Number of inventory entries (unique instances + stack rows). */
  count: number
  /** Total selectable units (unique instances count as 1, stacks as qty). */
  qty: number
  minValueCents: number
  maxValueCents: number
  totalValueCents: number
  floatRangeMicro: FloatRangeMicro | null
  /** Entries currently locked on any platform or listed/escrowed. */
  locks: number
  /** Entries explicitly marked non-tradable. */
  nonTradable: number
  instances: T[]
  stacks: T[]
  /** All entries in first-seen order. */
  items: T[]
}

export type GroupSelectionMode = 'give' | 'receive' | 'vault-buy' | 'sell'

export interface GroupStackSelection<T extends OwnedItem> {
  item: T
  sku: string
  stackId: string
  qty: number
}

export interface GroupSelection<T extends OwnedItem> {
  sku: GroupKey
  mode: GroupSelectionMode
  /** Total selected units. */
  qty: number
  /** Number of selected entries (instances + stack rows). */
  count: number
  valueCents: number
  instances: T[]
  stacks: Array<GroupStackSelection<T>>
  instanceIds: string[]
  /** Exact API stack lines (`{ sku, qty }`) aggregated per SKU. */
  stackLines: Array<{ sku: string; qty: number }>
}

export interface ExpandGroupOptions {
  nowMs?: number
}

export interface ExpandedGroupEntry<T extends OwnedItem> {
  item: T
  id: string
  isInstance: boolean
  qty: number
  unitValueCents: number
  valueCents: number
  floatMicro: number | null
  locked: boolean
  listed: boolean
  nonTradable: boolean
}

function finiteNumber(value: number | null | undefined): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null
}

function isStackItem(item: OwnedItem): boolean {
  return item.kind === 'stack'
}

/** Units represented by a single entry: stack quantity or 1 for a unique instance. */
export function ownedItemQty(item: OwnedItem): number {
  if (!isStackItem(item)) {
    return 1
  }
  const qty = finiteNumber(item.qty)
  return qty == null ? 0 : Math.max(0, Math.floor(qty))
}

function ownedItemId(item: OwnedItem): string {
  return item.id ?? item.instance_id ?? item.stack_id ?? ''
}

/** Exact instance/stack reference used in API payloads. */
export function ownedItemRef(item: OwnedItem): string {
  if (isStackItem(item)) {
    return item.stack_id ?? item.id ?? ''
  }
  return item.instance_id ?? item.id ?? ''
}

/** Unit FVM/value in cents with safe fallbacks for trade/vault item shapes. */
export function ownedItemUnitValueCents(item: OwnedItem): number {
  const direct =
    finiteNumber(item.unit_value_cents) ??
    finiteNumber(item.fvm_cents) ??
    finiteNumber(item.partner_value_cents)
  if (direct != null) {
    return direct
  }
  const total = finiteNumber(item.value_cents)
  const qty = ownedItemQty(item)
  if (total != null && qty > 0) {
    return Math.round(total / qty)
  }
  return 0
}

function ownedItemValueCents(item: OwnedItem): number {
  return (
    finiteNumber(item.value_cents) ??
    ownedItemUnitValueCents(item) * ownedItemQty(item)
  )
}

function floatMicroOf(item: OwnedItem): number | null {
  if (item.floatless) {
    return null
  }
  return finiteNumber(item.float_micro)
}

function selectionUnitPriceCents(item: OwnedItem, mode: GroupSelectionMode): number {
  if (mode === 'give') {
    return ownedItemUnitValueCents(item)
  }
  if (mode === 'sell') {
    return (
      finiteNumber(item.buyback_cents) ??
      finiteNumber(item.unit_buyback_cents) ??
      finiteNumber(item.buyback_value_cents) ??
      ownedItemUnitValueCents(item)
    )
  }
  return (
    finiteNumber(item.ask_price_cents) ??
    finiteNumber(item.unit_ask_cents) ??
    finiteNumber(item.price_cents) ??
    finiteNumber(item.unit_price_cents) ??
    finiteNumber(item.partner_value_cents) ??
    ownedItemUnitValueCents(item)
  )
}

function isLockedOrListed(item: OwnedItem, nowMs?: number): boolean {
  return isListedOrEscrowed(item) || isLockedOnAnyPlatform(item, nowMs)
}

/**
 * Groups items by SKU (first-seen order) with count/qty, unit-value range,
 * unique float range, lock/non-tradable counts and expandable entries.
 */
export function groupBySku<T extends OwnedItem>(
  items: T[],
  options: { nowMs?: number } = {},
): ItemGroup<T>[] {
  const grouped = new Map<GroupKey, T[]>()
  for (const item of items) {
    const existing = grouped.get(item.sku)
    if (existing) {
      existing.push(item)
    } else {
      grouped.set(item.sku, [item])
    }
  }

  const groups: ItemGroup<T>[] = []
  for (const [sku, entries] of grouped.entries()) {
    const instances: T[] = []
    const stacks: T[] = []
    let qty = 0
    let totalValueCents = 0
    let minValueCents: number | null = null
    let maxValueCents: number | null = null
    let minFloat: number | null = null
    let maxFloat: number | null = null
    let locks = 0
    let nonTradable = 0

    for (const entry of entries) {
      if (isStackItem(entry)) {
        stacks.push(entry)
      } else {
        instances.push(entry)
      }
      qty += ownedItemQty(entry)
      totalValueCents += ownedItemValueCents(entry)
      const unitValue = ownedItemUnitValueCents(entry)
      minValueCents = minValueCents == null ? unitValue : Math.min(minValueCents, unitValue)
      maxValueCents = maxValueCents == null ? unitValue : Math.max(maxValueCents, unitValue)
      if (!isStackItem(entry)) {
        const floatMicro = floatMicroOf(entry)
        if (floatMicro != null) {
          minFloat = minFloat == null ? floatMicro : Math.min(minFloat, floatMicro)
          maxFloat = maxFloat == null ? floatMicro : Math.max(maxFloat, floatMicro)
        }
      }
      if (isLockedOrListed(entry, options.nowMs)) {
        locks += 1
      }
      if (!isItemTradable(entry)) {
        nonTradable += 1
      }
    }

    const first = entries[0]
    groups.push({
      sku,
      displayName: itemDisplayName({
        display_name: first.display_name,
        name: first.name,
        base_name: first.base_name,
        base_id: first.base_id,
        sku: first.sku,
      }),
      count: entries.length,
      qty,
      minValueCents: minValueCents ?? 0,
      maxValueCents: maxValueCents ?? 0,
      totalValueCents,
      floatRangeMicro:
        minFloat != null && maxFloat != null
          ? { minMicro: minFloat, maxMicro: maxFloat }
          : null,
      locks,
      nonTradable,
      instances,
      stacks,
      items: entries,
    })
  }
  return groups
}

function isEligibleForSelection(item: OwnedItem, nowMs?: number): boolean {
  if (!isItemTradable(item)) {
    return false
  }
  if (!isAvailableForNonMarket(item, nowMs)) {
    return false
  }
  if (isStackItem(item)) {
    return ownedItemQty(item) > 0
  }
  return ownedItemRef(item).length > 0
}

function compareIds(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0
}

/** Deterministic mode ordering: cheapest first except sell (highest buyback). */
function compareItemsForMode<T extends OwnedItem>(
  a: T,
  b: T,
  mode: GroupSelectionMode,
): number {
  const priceA = selectionUnitPriceCents(a, mode)
  const priceB = selectionUnitPriceCents(b, mode)
  if (priceA !== priceB) {
    return mode === 'sell' ? priceB - priceA : priceA - priceB
  }
  const floatA = floatMicroOf(a)
  const floatB = floatMicroOf(b)
  if (floatA != null && floatB != null && floatA !== floatB) {
    // Give keeps the best (lowest) floats, so worse/higher floats go first.
    return mode === 'give' ? floatB - floatA : floatA - floatB
  }
  if ((floatA == null) !== (floatB == null)) {
    return floatA == null ? 1 : -1
  }
  return compareIds(ownedItemRef(a), ownedItemRef(b))
}

function emptySelection<T extends OwnedItem>(
  sku: GroupKey,
  mode: GroupSelectionMode,
): GroupSelection<T> {
  return {
    sku,
    mode,
    qty: 0,
    count: 0,
    valueCents: 0,
    instances: [],
    stacks: [],
    instanceIds: [],
    stackLines: [],
  }
}

export interface SelectGroupSubsetOptions {
  /** Manual hand-picked instance ids (expansion checkboxes) override the default subset. */
  manualInstanceIds?: readonly string[]
  nowMs?: number
}

/**
 * Selects `qty` units from a group deterministically (no engine mutation).
 * Blocked (locked/listed/escrowed on the non-market platform) and non-tradable
 * entries are excluded; partial quantities clamp to the eligible total.
 */
export function selectGroupSubset<T extends OwnedItem>(
  group: ItemGroup<T>,
  qty: number,
  mode: GroupSelectionMode,
  options: SelectGroupSubsetOptions = {},
): GroupSelection<T> {
  const eligibleItems = group.items.filter((item) => isEligibleForSelection(item, options.nowMs))
  const eligibleTotal = eligibleItems.reduce((sum, item) => sum + ownedItemQty(item), 0)
  const requested = finiteNumber(qty)
  const targetQty =
    requested == null ? 0 : Math.min(eligibleTotal, Math.max(0, Math.floor(requested)))
  if (targetQty <= 0) {
    return emptySelection(group.sku, mode)
  }

  if (options.manualInstanceIds != null) {
    const eligibleInstances = new Map<string, T>()
    for (const item of group.instances) {
      if (!isEligibleForSelection(item, options.nowMs)) {
        continue
      }
      const ref = ownedItemRef(item)
      if (!eligibleInstances.has(ref)) {
        eligibleInstances.set(ref, item)
      }
    }
    const selectedInstances: T[] = []
    const seen = new Set<string>()
    for (const id of options.manualInstanceIds) {
      if (seen.has(id)) {
        continue
      }
      const instance = eligibleInstances.get(id)
      if (!instance) {
        continue
      }
      seen.add(id)
      selectedInstances.push(instance)
      if (selectedInstances.length >= targetQty) {
        break
      }
    }
    const stackCandidates = eligibleItems
      .filter(isStackItem)
      .sort((a, b) => compareItemsForMode(a, b, mode))
    const selectedStacks = consumeStacks(
      stackCandidates,
      Math.max(0, targetQty - selectedInstances.length),
    )
    return buildSelection(group.sku, mode, selectedInstances, selectedStacks)
  }

  const sorted = [...eligibleItems].sort((a, b) => compareItemsForMode(a, b, mode))
  const selectedInstances: T[] = []
  const selectedStacks: Array<{ item: T; qty: number }> = []
  let remaining = targetQty
  for (const item of sorted) {
    if (remaining <= 0) {
      break
    }
    if (isStackItem(item)) {
      const take = Math.min(ownedItemQty(item), remaining)
      if (take > 0) {
        selectedStacks.push({ item, qty: take })
        remaining -= take
      }
    } else {
      selectedInstances.push(item)
      remaining -= 1
    }
  }
  return buildSelection(group.sku, mode, selectedInstances, selectedStacks)
}

function consumeStacks<T extends OwnedItem>(
  stacks: T[],
  remainingTarget: number,
): Array<{ item: T; qty: number }> {
  const selected: Array<{ item: T; qty: number }> = []
  let remaining = remainingTarget
  for (const item of stacks) {
    if (remaining <= 0) {
      break
    }
    const take = Math.min(ownedItemQty(item), remaining)
    if (take > 0) {
      selected.push({ item, qty: take })
      remaining -= take
    }
  }
  return selected
}

function buildSelection<T extends OwnedItem>(
  sku: GroupKey,
  mode: GroupSelectionMode,
  instances: T[],
  stackSelections: Array<{ item: T; qty: number }>,
): GroupSelection<T> {
  const stacks = stackSelections.map(({ item, qty }) => ({
    item,
    sku: item.sku,
    stackId: ownedItemRef(item),
    qty,
  }))
  const instanceIds = instances.map(ownedItemRef)
  const valueCents =
    instances.reduce((sum, item) => sum + ownedItemUnitValueCents(item), 0) +
    stacks.reduce((sum, entry) => sum + ownedItemUnitValueCents(entry.item) * entry.qty, 0)
  const stackQty = stacks.reduce((sum, entry) => sum + entry.qty, 0)
  const stackTotals = new Map<string, number>()
  for (const entry of stacks) {
    stackTotals.set(entry.sku, (stackTotals.get(entry.sku) ?? 0) + entry.qty)
  }
  return {
    sku,
    mode,
    qty: instances.length + stackQty,
    count: instances.length + stacks.length,
    valueCents,
    instances,
    stacks,
    instanceIds,
    stackLines: [...stackTotals.entries()].map(([lineSku, lineQty]) => ({
      sku: lineSku,
      qty: lineQty,
    })),
  }
}

/** Expands a group into per-entry detail rows for the instance checklist. */
export function expandGroup<T extends OwnedItem>(
  group: ItemGroup<T>,
  options: ExpandGroupOptions = {},
): ExpandedGroupEntry<T>[] {
  return group.items.map((item) => ({
    item,
    id: ownedItemId(item),
    isInstance: !isStackItem(item),
    qty: ownedItemQty(item),
    unitValueCents: ownedItemUnitValueCents(item),
    valueCents: ownedItemValueCents(item),
    floatMicro: floatMicroOf(item),
    locked: isLockedOnAnyPlatform(item, options.nowMs),
    listed: isListedOrEscrowed(item),
    nonTradable: !isItemTradable(item),
  }))
}
