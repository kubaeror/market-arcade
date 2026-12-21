import { ChevronLeft, ChevronRight, RotateCcw, Store } from 'lucide-react'

import type { TradeInventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { cardFromTradeItem } from '../../lib/trade'
import { setSelectionStackQty, type ItemSelection } from '../../lib/items'
import { Button } from '../ui/Button'
import { Skeleton } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { TradeItemCard } from './TradeItemCard'

const GRID_CLASS =
  'grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-4 min-[1680px]:grid-cols-5'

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
        <div className={GRID_CLASS} aria-label="Loading Trade inventory">
          {Array.from({ length: 10 }).map((_, index) => (
            <div key={index} className="rounded-[9px] border border-line bg-surface p-2">
              <Skeleton className="h-4 w-16" />
              <Skeleton className="mt-1 aspect-[4/3] w-full rounded-[6px]" />
              <Skeleton className="mt-2 h-3.5 w-4/5" />
              <Skeleton className="mt-1 h-2.5 w-1/2" />
              <Skeleton className="mt-2 h-4 w-1/3" />
            </div>
          ))}
        </div>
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
              leftIcon={<RotateCcw className="size-3.5" />}
            >
              Reset filters
            </Button>
          }
        />
      ) : (
        <div
          className={cn(GRID_CLASS, 'transition-opacity', isFetching && 'opacity-75')}
          data-testid="trade-grid"
        >
          {items.map((item, index) => {
            const key = `${item.kind}:${item.instance_id ?? item.sku}`
            const isInstance = item.kind === 'instance'
            const instanceId = item.instance_id ?? ''
            const selected = isInstance
              ? receive.instances.includes(instanceId)
              : (receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) > 0
            return (
              <TradeItemCard
                key={key}
                item={cardFromTradeItem(item)}
                mode="site"
                selected={selected}
                disabled={item.locked}
                worldTimeMs={worldTimeMs}
                onToggle={() => onToggleItem(item)}
                onQtyChange={(qty) =>
                  setReceive(setSelectionStackQty(receive, item.sku, qty, item.qty))
                }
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

      {totalPages > 1 && (
        <nav
          aria-label="Trade pagination"
          className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-line bg-surface px-3 py-2"
        >
          <p className="num text-[11px] text-text3">
            Page <span className="text-text2">{page}</span> of{' '}
            <span className="text-text2">{totalPages}</span> · {total.toLocaleString('en-US')}{' '}
            items
          </p>
          <div className="flex items-center gap-1.5">
            <Button
              variant="secondary"
              size="sm"
              disabled={page <= 1 || isFetching}
              onClick={() => onPage(Math.max(1, page - 1))}
              leftIcon={<ChevronLeft className="size-3.5" />}
            >
              Previous
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={page >= totalPages || isFetching}
              onClick={() => onPage(Math.min(totalPages, page + 1))}
              rightIcon={<ChevronRight className="size-3.5" />}
            >
              Next
            </Button>
          </div>
        </nav>
      )}
    </>
  )
}
