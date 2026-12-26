import { RotateCcw, Store } from 'lucide-react'

import type { ShopCatalogItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { shopItemBulkPurchasable, type ShopInstancePick } from '../../lib/shop'
import { Button } from '../ui/Button'
import { Pagination } from '../ui/Pagination'
import { SkeletonGrid } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { ShopItemCard } from './ShopItemCard'

const GRID_CLASS =
  'grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-4 min-[1680px]:grid-cols-5'

export interface ShopResultsProps {
  items: ShopCatalogItem[]
  onToggleItem: (item: ShopCatalogItem) => void
  stackQty: (sku: string) => number
  selectedInstance: (sku: string) => ShopInstancePick | undefined
  onQtyChange: (item: ShopCatalogItem, qty: number) => void
  issueForItem: (item: ShopCatalogItem) => string | null
  worldTimeMs: number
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
}

export function ShopResults({
  items,
  onToggleItem,
  stackQty,
  selectedInstance,
  onQtyChange,
  issueForItem,
  worldTimeMs,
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
}: ShopResultsProps) {
  return (
    <>
      {error != null && hasData && (
        <ErrorState
          error={error}
          title="Shop refresh failed — showing the last loaded catalog"
          onRetry={onRetry}
          compact
        />
      )}

      {loading && !hasData ? (
        <SkeletonGrid
          count={10}
          label="Loading VAULT730 Shop"
          columnsClassName={GRID_CLASS}
          variant="skin"
        />
      ) : error != null && !hasData ? (
        <ErrorState error={error} title="Could not load VAULT730 Shop" onRetry={onRetry} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Store className="size-5" />}
          title="No VAULT730 Shop items match these filters"
          description="Try clearing a filter, widening the price range or switching off promo-only. Keys, collectibles and souvenir-only stickers are never tradable."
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
          data-testid="shop-grid"
        >
          {items.map((item, index) => {
            const qty = stackQty(item.sku)
            const selected = shopItemBulkPurchasable(item)
              ? qty > 0
              : Boolean(selectedInstance(item.sku))
            return (
              <ShopItemCard
                key={item.sku}
                item={item}
                selected={selected}
                selectedQty={qty}
                selectedInstance={selectedInstance(item.sku)}
                worldTimeMs={worldTimeMs}
                onToggle={() => onToggleItem(item)}
                onQtyChange={(nextQty) => onQtyChange(item, nextQty)}
                maxQty={item.effective_available_units}
                favorite={Boolean(favorites?.has(item.sku))}
                onToggleFavorite={
                  onToggleFavorite ? () => onToggleFavorite(item.sku) : undefined
                }
                onInspect={onInspect ? () => onInspect(index) : undefined}
                issue={issueForItem(item)}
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
        ariaLabel="VAULT730 Shop pagination"
      />
    </>
  )
}
