import { useMemo, useState } from 'react'
import { PackageOpen } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { clearSelection, setSelectionStackQty, toggleSelectionInstance, type ItemSelection } from '../../lib/items'
import { NON_TRADABLE_REASON, countNonTradableItems, filterTradableItems } from '../../lib/tradability'
import { cardFromInventoryItem, type TradeCardData } from '../../lib/trade'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { EmptyState, InlineError } from '../ui/States'
import { Skeleton } from '../ui/Skeleton'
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

function isInventoryCardAvailable(item: InventoryItem): boolean {
  return !item.locked && item.status === 'available' && !item.escrow_order_id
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
      if (item.kind !== 'stack' || !isInventoryCardAvailable(item)) {
        out.push(item)
        continue
      }
      const existing = mergedStacks.get(item.sku)
      if (existing) {
        const merged = { ...existing, qty: existing.qty + item.qty }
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
  }, [tradableItems])

  const availableStackQty = useMemo(() => {
    const map = new Map<string, number>()
    for (const item of normalizedItems) {
      if (item.kind === 'stack' && isInventoryCardAvailable(item)) {
        map.set(item.sku, (map.get(item.sku) ?? 0) + item.qty)
      }
    }
    return map
  }, [normalizedItems])

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase()
    const list = normalizedItems.filter((item) => {
      if (statusFilter === 'available' && !isInventoryCardAvailable(item)) {
        return false
      }
      if (statusFilter === 'locked' && !item.locked) {
        return false
      }
      if (
        statusFilter === 'listed' &&
        item.status !== 'listed' &&
        !item.escrow_order_id
      ) {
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
  }, [normalizedItems, search, statusFilter, sort])

  const selectedUnits =
    selection.instances.length + selection.stacks.reduce((sum, line) => sum + line.qty, 0)

  const selectAllVisible = () => {
    const instances = [...selection.instances]
    const stacks = [...selection.stacks]
    for (const item of filtered) {
      if (!isInventoryCardAvailable(item)) {
        continue
      }
      if (item.kind === 'instance') {
        const id = item.instance_id ?? item.id
        if (!instances.includes(id)) {
          instances.push(id)
        }
      } else if (!stacks.some((line) => line.sku === item.sku && line.qty > 0)) {
        stacks.push({ sku: item.sku, qty: 1 })
      }
    }
    onChange({ instances, stacks })
  }

  return (
    <div className="flex min-w-0 flex-col gap-2.5" data-testid="trade-inventory-panel">
      <div className="flex items-baseline justify-between gap-2">
        <h2 className="font-display text-sm font-semibold text-white">
          Your inventory{' '}
          <span className="num text-xs font-normal text-text3">({normalizedItems.length})</span>
        </h2>
        <span className="num text-[10px] text-text3">{selectedUnits} selected</span>
      </div>
      <div className="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          onClick={selectAllVisible}
          disabled={filtered.length === 0}
          className="h-7 rounded-md border border-line bg-bg/50 px-2 text-[10px] font-medium text-text2 transition-colors hover:border-line-strong hover:text-text disabled:opacity-40"
        >
          Select all visible
        </button>
        {selectedUnits > 0 && (
          <button
            type="button"
            onClick={() => onChange(clearSelection())}
            className="h-7 rounded-md border border-line px-2 text-[10px] text-text3 transition-colors hover:border-loss/40 hover:text-loss"
          >
            Clear
          </button>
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
            { value: 'locked', label: 'Locked' },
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
        <div className="grid grid-cols-2 gap-2">
          {Array.from({ length: 6 }).map((_, index) => (
            <Skeleton key={index} className="h-40 rounded-[9px]" />
          ))}
        </div>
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
        <div className="rounded-lg border border-dashed border-line px-3 py-6 text-center">
          <p className="text-xs text-text3">No inventory items match this view.</p>
          <button
            type="button"
            className="mt-2 text-[11px] font-semibold text-lavender hover:underline"
            onClick={() => {
              setSearch('')
              setStatusFilter('all')
            }}
          >
            Clear inventory filters
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-2">
          {filtered.map((item, index) => {
            const available = isInventoryCardAvailable(item)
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
                      onChange(setSelectionStackQty(selection, item.sku, 1, maxQty))
                    }
                  }}
                  onQtyChange={(qty) =>
                    onChange(setSelectionStackQty(selection, item.sku, qty, maxQty))
                  }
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
