import { useEffect, useMemo, useState } from 'react'
import { ChevronDown, ChevronUp, Eraser, ListChecks, PackageOpen, Search } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { formatFloatMicro, formatUsd } from '../../lib/format'
import {
  clearSelection,
  mergeStackLockMetadata,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import {
  expandGroup,
  groupBySku,
  ownedItemRef,
  selectGroupSubset,
  type ItemGroup,
} from '../../lib/grouping'
import { isItemTradable, NON_TRADABLE_REASON, countNonTradableItems, filterTradableItems } from '../../lib/tradability'
import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedForNonMarket,
} from '../../lib/locks'
import { cardFromInventoryItem, type TradeCardData } from '../../lib/trade'
import { Button } from '../ui/Button'
import { QuantityStepper } from '../ui/QuantityControls'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { SkeletonGrid } from '../ui/Skeleton'
import { EmptyState, InlineEmpty, InlineError } from '../ui/States'
import { TradeItemCard } from './TradeItemCard'

export interface TradeInventoryPanelProps {
  items: InventoryItem[]
  selection: ItemSelection
  onChange: (next: ItemSelection) => void
  worldTimeMs: number
  loading?: boolean
  error?: unknown
  onRetry?: () => void
  favorites?: Set<string>
  onToggleFavorite?: (sku: string) => void
  onInspect?: (cards: TradeCardData[], index: number) => void
  bulkMode?: boolean
}

function isInventoryCardAvailable(item: InventoryItem, worldTimeMs: number): boolean {
  return isAvailableForNonMarket(item, worldTimeMs)
}

function replaceGroupInstances(
  selection: ItemSelection,
  groupItemIds: string[],
  nextIds: string[],
): ItemSelection {
  const removed = new Set(groupItemIds)
  const kept = selection.instances.filter((id) => !removed.has(id))
  const merged = [...kept]
  for (const id of nextIds) {
    if (!merged.includes(id)) {
      merged.push(id)
    }
  }
  return { ...selection, instances: merged }
}

export function TradeInventoryPanel({
  items,
  selection,
  onChange,
  worldTimeMs,
  loading = false,
  error,
  onRetry,
  favorites,
  onToggleFavorite,
  onInspect,
  bulkMode = false,
}: TradeInventoryPanelProps) {
  const [search, setSearch] = useState('')
  const [statusFilter, setStatusFilter] = useState('all')
  const [sort, setSort] = useState('value_desc')
  const [expandedSkus, setExpandedSkus] = useState<Set<string>>(() => new Set())
  const hiddenNonTradable = useMemo(() => countNonTradableItems(items), [items])
  const tradableItems = useMemo(() => filterTradableItems(items), [items])

  // Merge available stack rows sharing a SKU into one selectable card so the
  // UI never shows duplicate stack cards with the same selection state.
  const normalizedItems = useMemo(() => {
    const mergedStacks = new Map<string, InventoryItem>()
    const out: InventoryItem[] = []
    for (const item of tradableItems) {
      if (item.kind !== 'stack' || !isInventoryCardAvailable(item, worldTimeMs)) {
        out.push(item)
        continue
      }
      const existing = mergedStacks.get(item.sku)
      if (existing) {
        const merged = mergeStackLockMetadata(existing, item, worldTimeMs)
        mergedStacks.set(item.sku, merged)
        const index = out.findIndex((entry) => entry.kind === 'stack' && entry.sku === item.sku && entry === existing)
        if (index >= 0) {
          out[index] = merged
        }
      } else {
        const copy = { ...item }
        mergedStacks.set(item.sku, copy)
        out.push(copy)
      }
    }
    return out
  }, [tradableItems, worldTimeMs])

  const availableStackQty = useMemo(() => {
    const map = new Map<string, number>()
    for (const item of normalizedItems) {
      if (item.kind === 'stack' && isInventoryCardAvailable(item, worldTimeMs)) {
        map.set(item.sku, (map.get(item.sku) ?? 0) + item.qty)
      }
    }
    return map
  }, [normalizedItems, worldTimeMs])

  useEffect(() => {
    let next = selection
    for (const line of selection.stacks) {
      const maxQty = Math.max(0, availableStackQty.get(line.sku) ?? 0)
      if (line.qty > maxQty) {
        next = setSelectionStackQty(next, line.sku, maxQty, maxQty)
      }
    }
    if (next !== selection) {
      onChange(next)
    }
  }, [availableStackQty, onChange, selection])

  const filteredItems = useMemo(() => {
    const needle = search.trim().toLowerCase()
    const list = normalizedItems.filter((item) => {
      if (statusFilter === 'available' && !isInventoryCardAvailable(item, worldTimeMs)) {
        return false
      }
      if (statusFilter === 'locked' && !isLockedForNonMarket(item, worldTimeMs)) {
        return false
      }
      if (statusFilter === 'listed' && !isListedOrEscrowed(item)) {
        return false
      }
      if (!needle) {
        return true
      }
      return `${item.name} ${item.base_name} ${item.sku} ${item.category_name} ${item.collection_name ?? ''} ${item.wear ?? ''} ${item.edition ?? ''}`
        .toLowerCase()
        .includes(needle)
    })
    return [...list].sort((a, b) => {
      if (sort === 'name') {
        return a.name.localeCompare(b.name)
      }
      if (sort === 'value_asc') {
        return a.unit_value_cents - b.unit_value_cents
      }
      return b.unit_value_cents - a.unit_value_cents
    })
  }, [normalizedItems, search, statusFilter, sort, worldTimeMs])

  const groups = useMemo(
    () => groupBySku(filteredItems, { nowMs: worldTimeMs }),
    [filteredItems, worldTimeMs],
  )

  const orderedGroups = useMemo(() => {
    const sorted = [...groups]
    sorted.sort((a, b) => {
      const firstA = a.items[0]
      const firstB = b.items[0]
      if (sort === 'name') {
        return a.displayName.localeCompare(b.displayName)
      }
      if (sort === 'value_asc') {
        return (firstA?.unit_value_cents ?? 0) - (firstB?.unit_value_cents ?? 0)
      }
      return (firstB?.unit_value_cents ?? 0) - (firstA?.unit_value_cents ?? 0)
    })
    return sorted
  }, [groups, sort])

  const selectedUnits =
    selection.instances.length + selection.stacks.reduce((sum, line) => sum + line.qty, 0)

  const selectAllVisible = () => {
    const instances = [...selection.instances]
    const stackQty = new Map(selection.stacks.map((line) => [line.sku, line.qty]))
    for (const item of filteredItems) {
      if (!isInventoryCardAvailable(item, worldTimeMs)) {
        continue
      }
      if (item.kind === 'instance') {
        const id = item.instance_id ?? item.id
        if (!instances.includes(id)) {
          instances.push(id)
        }
      } else {
        const maxQty = Math.max(1, availableStackQty.get(item.sku) ?? item.qty)
        stackQty.set(item.sku, maxQty)
      }
    }
    const stacks = [...stackQty.entries()]
      .filter(([, qty]) => qty > 0)
      .map(([sku, qty]) => ({ sku, qty }))
    onChange({ instances, stacks })
  }

  const toggleExpanded = (sku: string) => {
    setExpandedSkus((current) => {
      const next = new Set(current)
      if (next.has(sku)) {
        next.delete(sku)
      } else {
        next.add(sku)
      }
      return next
    })
  }

  const selectGroup = (group: ItemGroup<InventoryItem>, qty: number) => {
    const groupIds = group.instances.map(ownedItemRef)
    const subset = selectGroupSubset(group, qty, 'give', { nowMs: worldTimeMs })
    onChange(replaceGroupInstances(selection, groupIds, subset.instanceIds))
  }

  const inspectCards = filteredItems.map((entry) =>
    cardFromInventoryItem({
      ...entry,
      qty: entry.kind === 'instance' ? 1 : entry.qty,
    }),
  )

  return (
    <div className="flex min-w-0 flex-col gap-2.5" data-testid="trade-inventory-panel">
      <div className="flex items-baseline justify-between gap-2">
        <h2 className="font-display text-sm font-semibold text-white">
          Your inventory{' '}
          <span className="num text-xs font-normal text-text3">({normalizedItems.length})</span>
        </h2>
        <span className="num text-micro text-text3">{selectedUnits} selected</span>
      </div>
      <div className="flex flex-wrap items-center gap-1.5">
        <Button
          variant="secondary"
          size="xs"
          onClick={selectAllVisible}
          disabled={filteredItems.length === 0}
          leftIcon={<ListChecks className="size-3" aria-hidden />}
        >
          Select all visible
        </Button>
        {selectedUnits > 0 && (
          <Button
            variant="ghost"
            size="xs"
            onClick={() => onChange(clearSelection())}
            leftIcon={<Eraser className="size-3" aria-hidden />}
          >
            Clear
          </Button>
        )}
      </div>
      {hiddenNonTradable > 0 && (
        <p
          role="note"
          className="rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-[10px] leading-relaxed text-text3"
        >
          {hiddenNonTradable} non-tradable item{hiddenNonTradable === 1 ? '' : 's'} hidden —{' '}
          {NON_TRADABLE_REASON}
        </p>
      )}
      <SearchInput
        value={search}
        onChange={setSearch}
        placeholder="Search inventory…"
        aria-label="Search your inventory"
        inputSize="sm"
      />
      <div className="grid grid-cols-2 gap-1.5">
        <Select
          aria-label="Filter inventory status"
          size="sm"
          value={statusFilter}
          onChange={setStatusFilter}
          options={[
            { value: 'all', label: 'All items' },
            { value: 'available', label: 'Available' },
            { value: 'locked', label: 'Locked on Vault/Trade' },
            { value: 'listed', label: 'Listed' },
          ]}
        />
        <Select
          aria-label="Sort inventory"
          size="sm"
          value={sort}
          onChange={setSort}
          options={[
            { value: 'value_desc', label: 'Value high → low' },
            { value: 'value_asc', label: 'Value low → high' },
            { value: 'name', label: 'Name A–Z' },
          ]}
        />
      </div>

      {loading && items.length === 0 ? (
        <SkeletonGrid count={6} label="Loading your inventory" columnsClassName="grid-cols-2 gap-2" variant="skin" />
      ) : error && items.length === 0 ? (
        <InlineError error={error} onRetry={onRetry} />
      ) : tradableItems.length === 0 ? (
        <EmptyState
          title={hiddenNonTradable > 0 ? 'No tradable inventory' : 'Your inventory is empty'}
          description={
            hiddenNonTradable > 0
              ? `${NON_TRADABLE_REASON} Your items stay owned in Inventory.`
              : 'Buy items on the Market or VAULT730 to start trading.'
          }
          icon={<PackageOpen className="size-5" />}
          className="py-6"
        />
      ) : filteredItems.length === 0 ? (
        <InlineEmpty
          icon={<Search className="size-3.5" aria-hidden />}
          action={
            <button
              type="button"
              className="text-micro font-semibold text-lavender hover:underline"
              onClick={() => {
                setSearch('')
                setStatusFilter('all')
              }}
            >
              Clear inventory filters
            </button>
          }
        >
          No inventory items match this view.
        </InlineEmpty>
      ) : (
        <div className="grid grid-cols-2 gap-2">
          {orderedGroups.map((group) => {
            const stackItem =
              group.stacks.length > 0 && group.instances.length === 0 ? group.stacks[0] : null
            if (stackItem) {
              const maxQty = Math.max(1, availableStackQty.get(stackItem.sku) ?? stackItem.qty)
              const selectedQty = selection.stacks.find((line) => line.sku === stackItem.sku)?.qty ?? 0
              const selected = selectedQty > 0
              const available = isInventoryCardAvailable(stackItem, worldTimeMs)
              return (
                <div key={`stack:${stackItem.id}`} className={cn(!available && 'select-none')}>
                  <TradeItemCard
                    item={cardFromInventoryItem({
                      ...stackItem,
                      qty: Math.max(stackItem.qty, selectedQty),
                    })}
                    mode="inventory"
                    selected={selected}
                    disabled={!available}
                    worldTimeMs={worldTimeMs}
                    onToggle={() => {
                      if (!available) {
                        return
                      }
                      if (selected) {
                        onChange(setSelectionStackQty(selection, stackItem.sku, 0, maxQty))
                      } else {
                        onChange(setSelectionStackQty(selection, stackItem.sku, maxQty, maxQty))
                      }
                    }}
                    onQtyChange={(qty) =>
                      onChange(setSelectionStackQty(selection, stackItem.sku, qty, maxQty))
                    }
                    selectedQty={selectedQty}
                    maxQty={maxQty}
                    favorite={Boolean(favorites?.has(stackItem.sku))}
                    onToggleFavorite={
                      onToggleFavorite ? () => onToggleFavorite(stackItem.sku) : undefined
                    }
                    onInspect={
                      onInspect
                        ? () => onInspect(inspectCards, filteredItems.indexOf(stackItem))
                        : undefined
                    }
                    bulkMode={bulkMode}
                  />
                </div>
              )
            }

            const first = group.instances[0] ?? group.items[0]
            if (!first) {
              return null
            }

            if (group.count === 1) {
              const item = first
              const available = isInventoryCardAvailable(item, worldTimeMs)
              const instanceId = item.instance_id ?? item.id
              const isInstance = item.kind === 'instance'
              const selected = isInstance
                ? selection.instances.includes(instanceId)
                : (selection.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) > 0
              const maxQty = isInstance ? 1 : Math.max(1, availableStackQty.get(item.sku) ?? item.qty)
              const selectedQty = isInstance
                ? 1
                : (selection.stacks.find((line) => line.sku === item.sku)?.qty ?? 0)
              return (
                <div key={`${item.kind}:${item.id}`} className={cn(!available && 'select-none')}>
                  <TradeItemCard
                    item={cardFromInventoryItem({
                      ...item,
                      qty: isInstance ? 1 : Math.max(item.qty, selectedQty),
                    })}
                    mode="inventory"
                    selected={selected}
                    disabled={!available}
                    worldTimeMs={worldTimeMs}
                    onToggle={() => {
                      if (!available) {
                        return
                      }
                      if (isInstance) {
                        onChange(toggleSelectionInstance(selection, instanceId))
                      } else if (selected) {
                        onChange(setSelectionStackQty(selection, item.sku, 0, maxQty))
                      } else {
                        onChange(setSelectionStackQty(selection, item.sku, maxQty, maxQty))
                      }
                    }}
                    onQtyChange={(qty) =>
                      onChange(setSelectionStackQty(selection, item.sku, qty, maxQty))
                    }
                    selectedQty={selectedQty}
                    maxQty={maxQty}
                    favorite={Boolean(favorites?.has(item.sku))}
                    onToggleFavorite={
                      onToggleFavorite ? () => onToggleFavorite(item.sku) : undefined
                    }
                    onInspect={
                      onInspect
                        ? () => onInspect(inspectCards, filteredItems.indexOf(item))
                        : undefined
                    }
                    bulkMode={bulkMode}
                  />
                </div>
              )
            }

            const expanded = expandedSkus.has(group.sku)
            const groupIds = group.instances.map(ownedItemRef)
            const selectedCount = groupIds.filter((id) => selection.instances.includes(id)).length
            const available = group.instances.some((item) =>
              isInventoryCardAvailable(item, worldTimeMs),
            )
            const expandedEntries = expanded
              ? expandGroup(group, { nowMs: worldTimeMs })
              : []
            return (
              <div
                key={`group:${group.sku}`}
                data-testid="trade-group-card"
                data-group-sku={group.sku}
                className={cn(!available && 'select-none')}
              >
                <TradeItemCard
                  item={cardFromInventoryItem({ ...first, qty: 1 })}
                  mode="inventory"
                  selected={selectedCount > 0}
                  disabled={!available}
                  worldTimeMs={worldTimeMs}
                  onToggle={() => {
                    if (!available) {
                      return
                    }
                    if (selectedCount > 0) {
                      onChange(replaceGroupInstances(selection, groupIds, []))
                    } else {
                      selectGroup(group, group.qty)
                    }
                  }}
                  favorite={Boolean(favorites?.has(first.sku))}
                  onToggleFavorite={
                    onToggleFavorite ? () => onToggleFavorite(first.sku) : undefined
                  }
                  onInspect={
                    onInspect
                      ? () => onInspect(inspectCards, filteredItems.indexOf(first))
                      : undefined
                  }
                  bulkMode={bulkMode}
                  badgeText={`×${group.qty}`}
                  extraContent={
                    <div className="mt-2 space-y-1.5" data-testid="trade-group-controls">
                      <div className="flex flex-wrap items-center justify-between gap-1.5">
                        <span className="num text-micro text-text3">
                          Selected{' '}
                          <span className="font-semibold text-text">{selectedCount}</span> of{' '}
                          <span className="font-semibold text-text">{group.qty}</span>
                        </span>
                        <button
                          type="button"
                          onClick={() => toggleExpanded(group.sku)}
                          aria-expanded={expanded}
                          aria-label={`${expanded ? 'Hide' : 'Show'} ${group.qty} instances of ${group.displayName}`}
                          className="inline-flex items-center gap-1 rounded-md border border-line bg-raised/70 px-1.5 py-0.75 text-micro font-medium text-text2 transition-colors hover:border-lavender/45 hover:text-lavender"
                        >
                          {expanded ? (
                            <ChevronUp className="size-3" aria-hidden />
                          ) : (
                            <ChevronDown className="size-3" aria-hidden />
                          )}
                          {expanded ? 'Hide instances' : 'Show instances'}
                        </button>
                      </div>
                      {selectedCount > 0 && (
                        <div className="border-t border-line/70 pt-1.5">
                          <p className="num mb-1 text-micro text-text3" data-testid="trade-selected-qty">
                            Selected {selectedCount} of {group.qty}
                          </p>
                          <QuantityStepper
                            value={selectedCount}
                            min={1}
                            max={group.qty}
                            onChange={(qty) => selectGroup(group, qty)}
                            label={`${group.displayName} quantity`}
                            showSlider={group.qty > 10}
                            quickMax={false}
                            className="[&_button]:size-6 [&_button]:rounded-md [&_input]:h-6 [&_input]:w-9 [&_input]:text-body-lg"
                          />
                        </div>
                      )}
                      {expanded && (
                        <div
                          className="space-y-1 border-t border-line/70 pt-1.5"
                          data-testid="trade-group-instances"
                        >
                          {expandedEntries.map((entry, index) => {
                            const ref = ownedItemRef(entry.item)
                            const eligible =
                              isInventoryCardAvailable(entry.item, worldTimeMs) &&
                              isItemTradable(entry.item)
                            const checked = selection.instances.includes(ref)
                            const floatText =
                              entry.floatMicro != null ? formatFloatMicro(entry.floatMicro) : null
                            const variant = [
                              wearLabel(entry.item.wear),
                              editionLabel(entry.item.edition),
                            ]
                              .filter(Boolean)
                              .join(' · ')
                            return (
                              <label
                                key={ref}
                                data-testid="trade-group-instance-row"
                                data-instance-id={ref}
                                className={cn(
                                  'flex cursor-pointer items-center gap-2 rounded-md border px-2 py-1 text-micro transition-colors',
                                  checked
                                    ? 'border-lavender/45 bg-lavender/[0.06]'
                                    : 'border-line/80 bg-bg/40',
                                  !eligible && 'cursor-not-allowed opacity-55',
                                )}
                              >
                                <input
                                  type="checkbox"
                                  checked={checked}
                                  disabled={!eligible}
                                  onChange={() => {
                                    if (!eligible) {
                                      return
                                    }
                                    onChange(toggleSelectionInstance(selection, ref))
                                  }}
                                  aria-label={`Select ${group.displayName} instance ${
                                    floatText ?? index + 1
                                  }`}
                                  className="size-3.5 shrink-0 accent-lavender"
                                />
                                <span className="num w-[54px] shrink-0 font-semibold text-text">
                                  {floatText ?? '—'}
                                </span>
                                <span className="min-w-0 flex-1 truncate text-text2">
                                  {variant || '—'}
                                </span>
                                <span className="num shrink-0 text-text">
                                  {formatUsd(entry.unitValueCents)}
                                </span>
                              </label>
                            )
                          })}
                        </div>
                      )}
                    </div>
                  }
                />
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
