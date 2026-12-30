import { useMemo } from 'react'

import type { UpgradeInputSummary } from '../../api/games'
import type { InventoryItem } from '../../api/types'
import { useInventory } from '../../hooks/queries'
import {
  isListedOrEscrowed,
  isLockedForNonMarket,
  lockShortLabel,
} from '../../lib/locks'
import { itemDisplayName } from '../../lib/skuDisplay'
import { selectAllEligibleInventory } from '../../lib/pickerSelection'
import { isItemTradable } from '../../lib/tradability'

export const MAX_STAKE_UNITS = 20

export interface UpgraderStakeSelection {
  instance_ids: string[]
  stacks: Array<{ sku: string; qty: number }>
}

export interface UpgraderItemPickerProps {
  value: UpgraderStakeSelection
  onChange: (next: UpgraderStakeSelection) => void
  disabled?: boolean
  inputSummaries?: UpgradeInputSummary[]
  className?: string
  /** World time used to treat expired cached locks as inert. */
  worldTimeMs?: number
}

export interface StakeEntry {
  key: string
  itemId: string
  kind: 'instance' | 'stack'
  item: InventoryItem
  sku: string
  name: string
  maxQty: number
  unitValueCents: number
  unavailableReason: string | null
}

function itemUnavailableReason(item: InventoryItem, worldTimeMs: number): string | null {
  if (!isItemTradable(item)) {
    return 'Not tradable'
  }
  if (item.promo_purchase) {
    return 'Promo purchase cannot be staked'
  }
  if (isListedOrEscrowed(item)) {
    return 'Escrowed / listed on the market'
  }
  const lockKind = (item.lock_kind ?? '').toLowerCase()
  if (lockKind.includes('collateral') || lockKind.includes('pledge')) {
    return 'Pledged as collateral'
  }
  // Games are Platform 2: a Market-only lock leaves the item stakeable;
  // only a Vault/Trade lock blocks selection (same-platform actions stay on).
  if (isLockedForNonMarket(item, worldTimeMs)) {
    return lockShortLabel(item, worldTimeMs) ?? 'Locked on Vault/Trade'
  }
  if (item.qty <= 0) {
    return 'No eligible units'
  }
  if (item.kind === 'instance' && !(item.instance_id ?? item.id)) {
    return 'No eligible lot'
  }
  return null
}

function flattenInventoryItems(items: InventoryItem[] | undefined, groups: InventoryItem[][] | undefined): InventoryItem[] {
  if (items && items.length > 0) {
    return items
  }
  if (!groups) {
    return []
  }
  return groups.flat()
}

function buildStakeEntries(items: InventoryItem[], worldTimeMs: number): StakeEntry[] {
  const entries: StakeEntry[] = []
  const stackGroups = new Map<string, InventoryItem[]>()
  for (const item of items) {
    if (item.kind === 'stack') {
      const existing = stackGroups.get(item.sku)
      if (existing) {
        existing.push(item)
      } else {
        stackGroups.set(item.sku, [item])
      }
      continue
    }
    const reason = itemUnavailableReason(item, worldTimeMs)
    entries.push({
      key: `instance:${item.id}`,
      itemId: item.instance_id ?? item.id,
      kind: 'instance',
      item,
      sku: item.sku,
      name: itemDisplayName({ name: item.name, sku: item.sku }),
      maxQty: reason ? 0 : 1,
      unitValueCents: item.unit_value_cents,
      unavailableReason: reason,
    })
  }
  for (const [sku, lots] of stackGroups.entries()) {
    const eligibleLots = lots.filter((lot) => itemUnavailableReason(lot, worldTimeMs) === null)
    const maxQty = eligibleLots.reduce((sum, lot) => sum + Math.max(0, lot.qty), 0)
    const representative = eligibleLots[0] ?? lots[0]
    const name = itemDisplayName({ name: representative.name, sku })
    entries.push({
      key: `stack:${sku}`,
      itemId: representative.id,
      kind: 'stack',
      item: representative,
      sku,
      name,
      maxQty,
      unitValueCents: representative.unit_value_cents,
      unavailableReason:
        maxQty > 0
          ? null
          : (itemUnavailableReason(representative, worldTimeMs) ?? 'No eligible lots'),
    })
  }
  return entries
}

function totalStakeUnits(selection: UpgraderStakeSelection): number {
  return (
    selection.instance_ids.length +
    selection.stacks.reduce((sum, input) => sum + Math.max(0, input.qty), 0)
  )
}

export function useUpgraderItemPicker({
  value,
  onChange,
  disabled = false,
  inputSummaries,
  worldTimeMs = 0,
}: Pick<
  UpgraderItemPickerProps,
  'value' | 'onChange' | 'disabled' | 'inputSummaries' | 'worldTimeMs'
>) {
  const inventoryQuery = useInventory()
  const inventory = inventoryQuery.data
  const items = useMemo(
    () =>
      flattenInventoryItems(
        inventory?.items,
        inventory?.groups?.map((group) => group.items),
      ),
    [inventory?.items, inventory?.groups],
  )
  const entries = useMemo(() => buildStakeEntries(items, worldTimeMs), [items, worldTimeMs])
  const entryByKey = useMemo(
    () => new Map(entries.map((entry) => [entry.key, entry])),
    [entries],
  )
  const totalUnits = totalStakeUnits(value)
  const selectedCount = value.instance_ids.length + value.stacks.length
  const anyEligible = entries.some((entry) => entry.unavailableReason === null)
  const selectAllTarget = useMemo(() => {
    const eligibleItems = items.filter(
      (item) => itemUnavailableReason(item, worldTimeMs) === null,
    )
    const next = selectAllEligibleInventory(eligibleItems, {
      mode: 'give',
      maxUnits: MAX_STAKE_UNITS,
      nowMs: worldTimeMs,
    })
    return {
      instance_ids: next.instances,
      stacks: next.stacks.map((line) => ({ sku: line.sku, qty: line.qty })),
    } satisfies UpgraderStakeSelection
  }, [items, worldTimeMs])
  const selectableUnits =
    selectAllTarget.instance_ids.length +
    selectAllTarget.stacks.reduce((sum, line) => sum + line.qty, 0)
  const selectedValueCents = useMemo(() => {
    let total = 0
    for (const instanceId of value.instance_ids) {
      const entry = entries.find(
        (candidate) => candidate.kind === 'instance' && candidate.itemId === instanceId,
      )
      total += entry?.unitValueCents ?? 0
    }
    for (const line of value.stacks) {
      const entry = entryByKey.get(`stack:${line.sku}`)
      total += (entry?.unitValueCents ?? 0) * line.qty
    }
    return total
  }, [entryByKey, entries, value])

  const toggleInstance = (instanceId: string, nextSelected: boolean) => {
    if (nextSelected) {
      if (totalUnits >= MAX_STAKE_UNITS || value.instance_ids.includes(instanceId)) {
        return
      }
      onChange({ ...value, instance_ids: [...value.instance_ids, instanceId] })
      return
    }
    onChange({
      ...value,
      instance_ids: value.instance_ids.filter((id) => id !== instanceId),
    })
  }

  const setStackQty = (sku: string, rawQty: number) => {
    const entry = entryByKey.get(`stack:${sku}`)
    const existing = value.stacks.find((input) => input.sku === sku)
    const currentQty = existing?.qty ?? 0
    const otherUnits = totalUnits - currentQty
    const maxForThis = Math.min(
      entry?.maxQty ?? 0,
      Math.max(0, MAX_STAKE_UNITS - otherUnits),
    )
    const clamped = Number.isFinite(rawQty)
      ? Math.max(0, Math.min(maxForThis, Math.floor(rawQty)))
      : 0
    const rest = value.stacks.filter((input) => input.sku !== sku)
    if (clamped <= 0) {
      onChange({ ...value, stacks: rest })
      return
    }
    const nextStacks = existing
      ? value.stacks.map((input) => (input.sku === sku ? { ...input, qty: clamped } : input))
      : [...value.stacks, { sku, qty: clamped }]
    void rest
    onChange({ ...value, stacks: nextStacks })
  }

  const removeSelected = (kind: 'instance' | 'stack', idOrSku: string) => {
    if (kind === 'instance') {
      onChange({
        ...value,
        instance_ids: value.instance_ids.filter((id) => id !== idOrSku),
      })
    } else {
      onChange({ ...value, stacks: value.stacks.filter((input) => input.sku !== idOrSku) })
    }
  }

  return {
    inventoryQuery,
    inventory,
    disabled,
    inputSummaries,
    entries,
    entryByKey,
    totalUnits,
    selectedCount,
    anyEligible,
    selectAllTarget,
    selectableUnits,
    selectedValueCents,
    toggleInstance,
    setStackQty,
    removeSelected,
  }
}
