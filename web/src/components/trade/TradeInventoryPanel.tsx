import { useEffect, useMemo, useState } from 'react'
import { Eraser, ListChecks, PackageOpen, Search } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { clearSelection, mergeStackLockMetadata, setSelectionStackQty, toggleSelectionInstance, type ItemSelection } from '../../lib/items'
import { NON_TRADABLE_REASON, countNonTradableItems, filterTradableItems } from '../../lib/tradability'
import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedForNonMarket,
} from '../../lib/locks'
import { cardFromInventoryItem, type TradeCardData } from '../../lib/trade'
import { Button } from '../ui/Button'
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

  const filtered = useMemo(() => {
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

  const selectedUnits =
    selection.instances.length + selection.stacks.reduce((sum, line) => sum + line.qty, 0)

  const selectAllVisible = () => {
    const instances = [...selection.instances]
    const stackQty = new Map(selection.stacks.map((line) => [line.sku, line.qty]))
    for (const item of filtered) {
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
          disabled={filtered.length === 0}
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
      ) : filtered.length === 0 ? (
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
          {filtered.map((item, index) => {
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
                      ? () =>
                          onInspect(
                            filtered.map((entry) =>
                              cardFromInventoryItem({
                                ...entry,
                                qty: entry.kind === 'instance' ? 1 : entry.qty,
                              }),
                            ),
                            index,
                          )
                      : undefined
                  }
                  bulkMode={bulkMode}
                />
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
