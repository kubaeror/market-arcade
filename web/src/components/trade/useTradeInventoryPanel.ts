import { useEffect, useMemo, useState } from 'react'

import type { InventoryItem } from '../../api/types'
import {
  clearSelection,
  mergeStackLockMetadata,
  selectionUnitCount,
  setSelectionStackQty,
  type ItemSelection,
} from '../../lib/items'
import {
  groupBySku,
  ownedItemRef,
  selectGroupSubset,
  type ItemGroup,
} from '../../lib/grouping'
import { countNonTradableItems, filterTradableItems } from '../../lib/tradability'
import {
  isListedOrEscrowed,
  isLockedForNonMarket,
} from '../../lib/locks'
import { cardFromInventoryItem, type TradeCardData } from '../../lib/trade'
import {
  selectAllEligibleInventory,
  selectionValueCents,
} from '../../lib/pickerSelection'
import { isInventoryCardAvailable, replaceGroupInstances } from './tradeInventoryModel'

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

export function useTradeInventoryPanel({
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

  const selectedUnits = selectionUnitCount(selection)
  const selectedValueCents = useMemo(
    () => selectionValueCents(selection, normalizedItems),
    [selection, normalizedItems],
  )
  const selectAllSelection = useMemo(
    () => selectAllEligibleInventory(filteredItems, { mode: 'give', nowMs: worldTimeMs }),
    [filteredItems, worldTimeMs],
  )
  const selectableUnits = selectionUnitCount(selectAllSelection)
  const hasActiveFilter = search.trim() !== '' || statusFilter !== 'all'

  const selectAllVisible = () => {
    onChange(selectAllSelection)
  }

  const clearAllSelection = () => {
    onChange(clearSelection())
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

  return {
    items,
    selection,
    onChange,
    worldTimeMs,
    loading,
    error,
    onRetry,
    favorites,
    onToggleFavorite,
    onInspect,
    bulkMode,
    search,
    setSearch,
    statusFilter,
    setStatusFilter,
    sort,
    setSort,
    expandedSkus,
    hiddenNonTradable,
    tradableItems,
    normalizedItems,
    availableStackQty,
    filteredItems,
    orderedGroups,
    selectedUnits,
    selectedValueCents,
    selectableUnits,
    hasActiveFilter,
    selectAllVisible,
    clearAllSelection,
    toggleExpanded,
    selectGroup,
    inspectCards,
  }
}

export type TradeInventoryPanelModel = ReturnType<typeof useTradeInventoryPanel>
