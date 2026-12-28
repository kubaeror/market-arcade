import { useMemo } from 'react'

import type { UpgradeInputSummary } from '../../api/games'
import type { InventoryItem } from '../../api/types'
import { useInventory } from '../../hooks/queries'
import { formatUsd } from '../../lib/format'
import {
  isListedOrEscrowed,
  isLockedForNonMarket,
  lockAriaLabel,
  lockShortLabel,
} from '../../lib/locks'
import { itemDisplayName } from '../../lib/skuDisplay'
import { shortRef } from '../../lib/actorLabels'
import { selectAllEligibleInventory } from '../../lib/pickerSelection'
import { isItemTradable } from '../../lib/tradability'
import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { Skeleton } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'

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

interface StakeEntry {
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

/** Stake picker backed by the profile inventory: unique instances and stack
 * quantities up to the 20-unit cap, with Vault/Trade-locked/escrowed/collateral/
 * promo items disabled and explained (Market-only locks remain stakeable). Server preview remains authoritative for intrinsic
 * values and chance. */
export function UpgraderItemPicker({
  value,
  onChange,
  disabled = false,
  inputSummaries,
  className,
  worldTimeMs = 0,
}: UpgraderItemPickerProps) {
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

  if (inventoryQuery.isLoading && !inventory) {
    return (
      <section
        aria-label="Upgrader stake items"
        data-testid="upgrader-item-picker"
        className={`games-panel games-panel-glow games-item-picker min-w-0 space-y-3 p-4 ${className ?? ''}`}
      >
        <h2 className="font-display text-sm font-semibold text-text">Stake inventory</h2>
        <div className="space-y-2" aria-hidden>
          {Array.from({ length: 4 }).map((_, index) => (
            <Skeleton key={index} className="h-14 w-full rounded-card" />
          ))}
        </div>
      </section>
    )
  }

  if (inventoryQuery.isError && !inventory) {
    return (
      <section
        aria-label="Upgrader stake items"
        data-testid="upgrader-item-picker"
        className={`games-panel games-panel-glow games-item-picker min-w-0 space-y-3 p-4 ${className ?? ''}`}
      >
        <h2 className="font-display text-sm font-semibold text-text">Stake inventory</h2>
        <ErrorState
          compact
          error={inventoryQuery.error}
          title="Could not load inventory"
          onRetry={() => void inventoryQuery.refetch()}
        />
      </section>
    )
  }

  return (
    <section
      aria-label="Upgrader stake items"
      data-testid="upgrader-item-picker"
      className={`games-panel games-panel-glow games-item-picker min-w-0 space-y-3 p-4 ${className ?? ''}`}
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Stake inventory</h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Select up to {MAX_STAKE_UNITS} units. Items locked on Vault/Trade, escrowed,
            collateral and promo items cannot be staked; Market-only locks do not block staking.
          </p>
        </div>
        <span
          data-testid="upgrader-stake-units"
          className="num games-chip games-count-badge inline-flex items-center"
        >
          {totalUnits} / {MAX_STAKE_UNITS} units
        </span>
      </header>

      <InventoryPickerToolbar
        onSelectAll={() => onChange(selectAllTarget)}
        onClear={() => onChange({ instance_ids: [], stacks: [] })}
        selectLabel="Select all"
        selectDisabled={disabled || selectableUnits === 0 || totalUnits >= MAX_STAKE_UNITS}
        clearDisabled={disabled || totalUnits === 0}
        selectedCount={totalUnits}
        totalCount={selectableUnits}
        selectedValueCents={selectedValueCents}
        disabled={disabled}
      />

      <div
        data-testid="upgrader-selected-stake"
        className="games-stake-tray space-y-2 p-3"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-[11px] font-semibold text-text2">
            Selected stake
            {selectedCount > 0 && (
              <span className="num ml-1.5 text-[10px] font-normal text-text3">
                {totalUnits} selected unit{totalUnits === 1 ? '' : 's'}
              </span>
            )}
          </p>
        </div>
        {selectedCount === 0 ? (
          <p className="text-xs text-text3">No stake selected.</p>
        ) : (
          <ul className="space-y-1.5">
            {value.instance_ids.map((instanceId) => {
              const entry =
                entries.find(
                  (candidate) =>
                    candidate.kind === 'instance' && candidate.itemId === instanceId,
                ) ?? entryByKey.get(`instance:${instanceId}`)
              const item = entry?.item
              const name = entry?.name ?? itemDisplayName({ sku: item?.sku ?? instanceId })
              const summary = inputSummaries?.find(
                (input) => input.kind === 'instance' && input.item_id === instanceId,
              )
              const unitValue = summary?.unit_intrinsic_value_cents ?? entry?.unitValueCents ?? 0
              const totalValue = summary?.total_intrinsic_value_cents ?? unitValue
              return (
                <li
                  key={`instance:${instanceId}`}
                  data-testid="upgrader-selected-line"
                  className="games-stake-line flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5 text-xs"
                >
                  <span className="min-w-0">
                    <span className="block truncate font-semibold text-text">{name}</span>
                    <span className="num text-[10px] text-text3">
                      qty 1 · unit {formatUsd(unitValue)} · total {formatUsd(totalValue)}
                    </span>
                  </span>
                  <button
                    type="button"
                    aria-label={`Remove ${name} from stake`}
                    disabled={disabled}
                    onClick={() => removeSelected('instance', instanceId)}
                    className="games-stake-remove rounded px-1.5 py-1 text-xs disabled:opacity-40"
                  >
                    ×
                  </button>
                </li>
              )
            })}
            {value.stacks.map((input) => {
              const entry = entryByKey.get(`stack:${input.sku}`)
              const name = entry?.name ?? itemDisplayName({ sku: input.sku })
              const matchingSummaries =
                inputSummaries?.filter(
                  (summary) => summary.kind === 'stack' && summary.sku === input.sku,
                ) ?? []
              const unitValue =
                matchingSummaries[0]?.unit_intrinsic_value_cents ?? entry?.unitValueCents ?? 0
              const totalValue =
                matchingSummaries.length > 0
                  ? matchingSummaries.reduce(
                      (sum, summary) => sum + summary.total_intrinsic_value_cents,
                      0,
                    )
                  : unitValue * input.qty
              return (
                <li
                  key={`stack:${input.sku}`}
                  data-testid="upgrader-selected-line"
                  className="games-stake-line flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5 text-xs"
                >
                  <span className="min-w-0">
                    <span className="block truncate font-semibold text-text">{name}</span>
                    <span className="num text-[10px] text-text3">
                      ×{input.qty} · unit {formatUsd(unitValue)} · total {formatUsd(totalValue)}
                    </span>
                  </span>
                  <button
                    type="button"
                    aria-label={`Remove ${name} from stake`}
                    disabled={disabled}
                    onClick={() => removeSelected('stack', input.sku)}
                    className="games-stake-remove rounded px-1.5 py-1 text-xs disabled:opacity-40"
                  >
                    ×
                  </button>
                </li>
              )
            })}
          </ul>
        )}
      </div>

      {entries.length === 0 ? (
        <EmptyState
          className="py-8"
          title="Inventory is empty"
          description="No inventory items are available to stake. Open game cases or buy items first."
        />
      ) : (
        <>
          {!anyEligible && (
            <p
              role="status"
              data-testid="upgrader-item-empty-state"
              className="rounded-card border border-warn/30 bg-warn/8 px-3 py-2 text-[11px] text-warn"
            >
              No eligible stake items — items locked on Vault/Trade, escrowed, collateral and
              promo-purchase items cannot be staked.
            </p>
          )}
          <ul className="max-h-[420px] space-y-1.5 overflow-y-auto pr-1">
            {entries.map((entry) => {
              const isSelectedInstance =
                entry.kind === 'instance' && value.instance_ids.includes(entry.itemId)
              const selectedStack = value.stacks.find((input) => input.sku === entry.sku)
              const selectedStackQty = selectedStack?.qty ?? 0
              const otherUnits = totalUnits - selectedStackQty
              const stackMax = Math.min(
                entry.maxQty,
                Math.max(0, MAX_STAKE_UNITS - otherUnits),
              )
              const instanceCapReached =
                !isSelectedInstance && totalUnits >= MAX_STAKE_UNITS
              const stackCapReached = selectedStackQty === 0 && stackMax <= 0
              const rowDisabled =
                disabled ||
                entry.unavailableReason !== null ||
                (entry.kind === 'instance' ? instanceCapReached : stackCapReached)
              return (
                <li
                  key={entry.key}
                  data-testid="upgrader-inventory-item"
                  data-item-id={entry.itemId}
                  data-sku={entry.sku}
                  data-kind={entry.kind}
                  data-selected={
                    entry.kind === 'instance' ? (isSelectedInstance ? 'true' : 'false') : selectedStackQty > 0 ? 'true' : 'false'
                  }
                  data-unavailable={entry.unavailableReason ? 'true' : 'false'}
                  className="games-inventory-card flex min-w-0 flex-wrap items-center gap-2.5 p-2.5"
                >
                  <span className="games-inventory-art flex size-10 shrink-0 items-center justify-center overflow-hidden">
                    <ItemImage image={entry.item.image} alt={entry.name} className="size-full p-1" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-xs font-semibold text-text" title={entry.name}>
                      {entry.name}
                    </p>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      <Badge tone="outline" data-tone="outline" className="games-chip px-1.5 py-0 text-micro">
                        {entry.kind === 'instance' ? 'Unique' : `Stack ×${entry.maxQty}`}
                      </Badge>
                      <span className="num text-[10px] text-text3">
                        {formatUsd(entry.unitValueCents)} unit value
                      </span>
                      {entry.unavailableReason && (
                        <span
                          data-testid="upgrader-item-unavailable-reason"
                          className="text-[10px] font-semibold text-warn"
                        >
                          {entry.unavailableReason}
                        </span>
                      )}
                      {entry.unavailableReason === null &&
                        lockShortLabel(entry.item, worldTimeMs) && (
                          <Badge
                            tone="outline"
                            data-tone="outline"
                            className="games-chip px-1.5 py-0 text-micro"
                            title={lockAriaLabel(entry.item, worldTimeMs) ?? undefined}
                          >
                            {lockShortLabel(entry.item, worldTimeMs)}
                          </Badge>
                        )}
                      {entry.unavailableReason === null &&
                        (entry.kind === 'instance'
                          ? instanceCapReached && !isSelectedInstance && '20-unit cap reached'
                          : stackCapReached && '20-unit cap reached')}
                    </div>
                  </div>
                  {entry.kind === 'instance' ? (
                    <label className="flex shrink-0 items-center gap-1.5 text-[11px] text-text2">
                      <input
                        type="checkbox"
                        aria-label={`Stake ${entry.name} (instance ${shortRef(entry.itemId)})`}
                        checked={isSelectedInstance}
                        disabled={rowDisabled}
                        onChange={(event) => toggleInstance(entry.itemId, event.target.checked)}
                        className="size-4 accent-lavender"
                      />
                      {isSelectedInstance ? 'Staked' : 'Stake'}
                    </label>
                  ) : (
                    <label className="flex shrink-0 items-center gap-1.5 text-[11px] text-text2">
                      <span className="sr-only">Stake quantity for {entry.name}</span>
                      <input
                        type="number"
                        min={0}
                        max={Math.max(0, stackMax)}
                        step={1}
                        inputMode="numeric"
                        aria-label={`Stake quantity for ${entry.name}`}
                        value={selectedStackQty}
                        disabled={rowDisabled}
                        onChange={(event) => {
                          const raw = event.target.value === '' ? 0 : Number(event.target.value)
                          setStackQty(entry.sku, raw)
                        }}
                        className="num h-8 w-16 rounded-control border border-line bg-bg px-2 text-center text-xs font-semibold text-text outline-none focus:border-purple/60 disabled:opacity-40"
                      />
                    </label>
                  )}
                </li>
              )
            })}
          </ul>
        </>
      )}
    </section>
  )
}
