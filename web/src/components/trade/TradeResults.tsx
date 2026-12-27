import { useEffect, useMemo, useState } from 'react'
import { ChevronDown, ChevronUp, RotateCcw, Store } from 'lucide-react'

import type { TradeInventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { formatFloatMicro, formatUsd } from '../../lib/format'
import {
  expandGroup,
  groupBySku,
  ownedItemRef,
  selectGroupSubset,
  type ItemGroup,
} from '../../lib/grouping'
import { cardFromTradeItem } from '../../lib/trade'
import { isLockedForNonMarket } from '../../lib/locks'
import { setSelectionStackQty, type ItemSelection } from '../../lib/items'
import { Button } from '../ui/Button'
import { QuantityStepper } from '../ui/QuantityControls'
import { Pagination } from '../ui/Pagination'
import { SkeletonGrid } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { TradeItemCard } from './TradeItemCard'

const GRID_CLASS =
  'grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-4 min-[1680px]:grid-cols-5'

export interface TradeResultsProps {
  items: TradeInventoryItem[]
  receive: ItemSelection
  setReceive: (next: ItemSelection) => void
  worldTimeMs: number
  onToggleItem: (item: TradeInventoryItem) => void
  loading: boolean
  error: unknown
  hasData: boolean
  isFetching: boolean
  onRetry: () => void
  total: number
  page: number
  totalPages: number
  onPage: (page: number) => void
  onResetFilters: () => void
  favorites?: Set<string>
  onToggleFavorite?: (sku: string) => void
  onInspect?: (index: number) => void
  bulkMode?: boolean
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

export function TradeResults({
  items,
  receive,
  setReceive,
  worldTimeMs,
  onToggleItem,
  loading,
  error,
  hasData,
  isFetching,
  onRetry,
  total,
  page,
  totalPages,
  onPage,
  onResetFilters,
  favorites,
  onToggleFavorite,
  onInspect,
  bulkMode = false,
}: TradeResultsProps) {
  const [expandedSkus, setExpandedSkus] = useState<Set<string>>(() => new Set())

  const stackQtyBySku = useMemo(() => {
    const map = new Map<string, number>()
    for (const item of items) {
      if (item.kind !== 'instance') {
        map.set(item.sku, Math.max(0, item.qty))
      }
    }
    return map
  }, [items])

  useEffect(() => {
    let next = receive
    for (const line of receive.stacks) {
      const maxQty = stackQtyBySku.get(line.sku)
      if (maxQty != null && line.qty > maxQty) {
        next = setSelectionStackQty(next, line.sku, maxQty, maxQty)
      }
    }
    if (next !== receive) {
      setReceive(next)
    }
  }, [receive, setReceive, stackQtyBySku])

  const groups = useMemo(() => groupBySku(items, { nowMs: worldTimeMs }), [items, worldTimeMs])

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

  const selectGroup = (group: ItemGroup<TradeInventoryItem>, qty: number) => {
    const groupIds = group.instances.map(ownedItemRef)
    const subset = selectGroupSubset(group, qty, 'receive', { nowMs: worldTimeMs })
    setReceive(replaceGroupInstances(receive, groupIds, subset.instanceIds))
  }

  const renderSingleItem = (item: TradeInventoryItem) => {
    const isInstance = item.kind === 'instance'
    const instanceId = item.instance_id ?? ''
    const selected = isInstance
      ? receive.instances.includes(instanceId)
      : (receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) > 0
    const selectedQty = isInstance
      ? 1
      : (receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0)
    const index = items.indexOf(item)
    return (
      <TradeItemCard
        key={`${item.kind}:${item.instance_id ?? item.sku}`}
        item={cardFromTradeItem(item)}
        mode="site"
        selected={selected}
        disabled={isLockedForNonMarket(item, worldTimeMs)}
        worldTimeMs={worldTimeMs}
        onToggle={() => onToggleItem(item)}
        onQtyChange={(qty) =>
          setReceive(setSelectionStackQty(receive, item.sku, qty, item.qty))
        }
        selectedQty={selectedQty}
        maxQty={item.qty}
        favorite={Boolean(favorites?.has(item.sku))}
        onToggleFavorite={
          onToggleFavorite ? () => onToggleFavorite(item.sku) : undefined
        }
        onInspect={onInspect ? () => onInspect(index) : undefined}
        bulkMode={bulkMode}
      />
    )
  }

  return (
    <>
      {error != null && hasData && (
        <ErrorState
          error={error}
          title="Quote refresh failed — showing the last loaded inventory"
          onRetry={onRetry}
          compact
        />
      )}

      {loading && !hasData ? (
        <SkeletonGrid
          count={10}
          label="Loading Trade inventory"
          columnsClassName={GRID_CLASS}
          variant="skin"
        />
      ) : error != null && !hasData ? (
        <ErrorState error={error} title="Could not load Trade inventory" onRetry={onRetry} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Store className="size-5" />}
          title="No Trade items match these filters"
          description="Try clearing a filter, widening the price range or switching partner. Below-Steam pricing and stock refresh from the live world."
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={onResetFilters}
              leftIcon={<RotateCcw className="size-3.5" aria-hidden />}
            >
              Reset filters
            </Button>
          }
        />
      ) : (
        <div
          className={cn('grid', GRID_CLASS, 'transition-opacity', isFetching && 'opacity-75')}
          data-testid="trade-grid"
        >
          {groups.map((group) => {
            if (group.instances.length === 0) {
              return group.items.map(renderSingleItem)
            }
            if (group.instances.length === 1) {
              return renderSingleItem(group.instances[0] as TradeInventoryItem)
            }
            const first = group.instances[0] as TradeInventoryItem
            const expanded = expandedSkus.has(group.sku)
            const groupIds = group.instances.map(ownedItemRef)
            const selectedCount = groupIds.filter((id) =>
              receive.instances.includes(id),
            ).length
            const disabled = group.instances.every((entry) =>
              isLockedForNonMarket(entry, worldTimeMs),
            )
            const expandedEntries = expanded
              ? expandGroup(group, { nowMs: worldTimeMs })
              : []
            return (
              <div
                key={`group:${group.sku}`}
                data-testid="trade-group-card"
                data-group-sku={group.sku}
                className={cn(disabled && 'select-none')}
              >
                <TradeItemCard
                  item={cardFromTradeItem({ ...first, qty: 1 })}
                  mode="site"
                  selected={selectedCount > 0}
                  disabled={disabled}
                  worldTimeMs={worldTimeMs}
                  onToggle={() => {
                    if (disabled) {
                      return
                    }
                    if (selectedCount > 0) {
                      setReceive(replaceGroupInstances(receive, groupIds, []))
                    } else {
                      selectGroup(group, group.qty)
                    }
                  }}
                  favorite={Boolean(favorites?.has(group.sku))}
                  onToggleFavorite={
                    onToggleFavorite ? () => onToggleFavorite(group.sku) : undefined
                  }
                  onInspect={onInspect ? () => onInspect(items.indexOf(first)) : undefined}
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
                            const eligible = !isLockedForNonMarket(
                              entry.item as TradeInventoryItem,
                              worldTimeMs,
                            )
                            const checked = receive.instances.includes(ref)
                            const floatText =
                              entry.floatMicro != null ? formatFloatMicro(entry.floatMicro) : null
                            const variant = [
                              wearLabel((entry.item as TradeInventoryItem).wear),
                              editionLabel((entry.item as TradeInventoryItem).edition),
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
                                    setReceive({
                                      ...receive,
                                      instances: checked
                                        ? receive.instances.filter((id) => id !== ref)
                                        : [...receive.instances, ref],
                                    })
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

      <Pagination
        page={page}
        totalPages={totalPages}
        total={total}
        itemLabel="items"
        onPageChange={onPage}
        disabled={isFetching}
        ariaLabel="Trade pagination"
      />
    </>
  )
}
