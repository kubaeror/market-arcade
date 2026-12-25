import { useEffect, useMemo } from 'react'
import { RotateCcw, Store } from 'lucide-react'

import type { TradeInventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { cardFromTradeItem } from '../../lib/trade'
import { isLockedForNonMarket } from '../../lib/locks'
import { setSelectionStackQty, type ItemSelection } from '../../lib/items'
import { Button } from '../ui/Button'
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
          {items.map((item, index) => {
            const key = `${item.kind}:${item.instance_id ?? item.sku}`
            const isInstance = item.kind === 'instance'
            const instanceId = item.instance_id ?? ''
            const selected = isInstance
              ? receive.instances.includes(instanceId)
              : (receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) > 0
            const selectedQty = isInstance
              ? 1
              : (receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0)
            return (
              <TradeItemCard
                key={key}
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
