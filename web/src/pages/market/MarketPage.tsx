import { useCallback, useEffect, useMemo, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { RotateCcw, Store } from 'lucide-react'

import { errorMessage } from '../../api/client'
import {
  useBootstrap,
  useMarketFacets,
  useMarketItems,
  useMyOrders,
  useToggleWatchlist,
  useWatchlist,
} from '../../hooks/queries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { cn } from '../../lib/cn'
import {
  activeMarketFilterCount,
  DEFAULT_MARKET_FILTERS,
  filtersForSavedView,
  marketFiltersToApiParams,
  marketFiltersToSearch,
  parseMarketFilters,
  type MarketFilters,
  type SavedView,
} from '../../lib/filters'
import { readMarketSavedViews, writeMarketSavedViews } from '../../lib/storage'
import { StorefrontPageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { Button } from '../../components/ui/Button'
import { FilterDrawer, FilterSidebar } from '../../components/ui/Filters'
import { Pagination } from '../../components/ui/Pagination'
import { EmptyState, ErrorState, PageLoadingState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'
import { MarketPulseBar } from '../../components/market/MarketPulseBar'
import { FilterPanel } from '../../components/market/FilterPanel'
import { MarketCard, MarketListRow } from '../../components/market/MarketCard'
import { MarketToolbar } from '../../components/market/MarketToolbar'
import { PriceBookStatus } from '../../components/market/PriceBookStatus'
import { MyOrdersDrawer } from '../../components/market/MyOrdersDrawer'
import { AutoBuyRulesDrawer } from '../../components/market/AutoBuyRulesDrawer'

export function MarketPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const toast = useToast()
  const bootstrap = useBootstrap()
  const [filtersDrawerOpen, setFiltersDrawerOpen] = useState(false)
  const [ordersOpen, setOrdersOpen] = useState(false)
  const [autoBuyOpen, setAutoBuyOpen] = useState(false)

  const filters = useMemo(() => parseMarketFilters(searchParams), [searchParams])
  const updateFilters = useCallback(
    (patch: Partial<MarketFilters>) => {
      const next: MarketFilters = { ...filters, ...patch }
      if (patch.page === undefined) {
        next.page = 1
      }
      setSearchParams(marketFiltersToSearch(next), { replace: true })
    },
    [filters, setSearchParams],
  )

  const apiParams = useMemo(() => marketFiltersToApiParams(filters), [filters])
  const debouncedParams = useDebouncedValue(apiParams, 260)
  const itemsQuery = useMarketItems(debouncedParams)
  const facetsQuery = useMarketFacets()

  const watchlist = useWatchlist(true)
  const {
    isPending: watchPending,
    variables: watchVariables,
    mutate: toggleWatch,
  } = useToggleWatchlist()
  const watchedSet = useMemo(() => new Set(watchlist.data?.items ?? []), [watchlist.data?.items])
  const openOrders = useMyOrders('open', true)

  const [savedViews, setSavedViews] = useState<SavedView[]>(() =>
    readMarketSavedViews<SavedView>(),
  )
  useEffect(() => {
    writeMarketSavedViews(savedViews)
  }, [savedViews])

  const onToggleWatch = useCallback(
    (sku: string, next: boolean) => {
      if (watchPending) {
        return
      }
      toggleWatch(
        { sku, watched: next },
        {
          onSuccess: (data) => {
            toast.success(
              data.toggle?.watched ?? next
                ? 'Added to your watchlist.'
                : 'Removed from your watchlist.',
              'Watchlist',
            )
          },
          onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
        },
      )
    },
    [toast, toggleWatch, watchPending],
  )

  const categories = bootstrap.data?.categories ?? []
  const activeCount = activeMarketFilterCount(filters)
  const resetFilters = () => {
    setSearchParams(
      marketFiltersToSearch({ ...DEFAULT_MARKET_FILTERS, view: filters.view }),
      { replace: true },
    )
  }

  const applyView = (view: SavedView) => {
    setSearchParams(
      marketFiltersToSearch({ ...view.filters, view: filters.view, page: 1 }),
      { replace: false },
    )
    setFiltersDrawerOpen(false)
    toast.info(`Applied saved view “${view.name}”.`, 'Saved view')
  }

  const saveView = (name: string) => {
    const entry: SavedView = {
      id: `view_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
      name,
      filters: filtersForSavedView(filters),
      createdAt: Date.now(),
    }
    setSavedViews((current) => [...current.filter((view) => view.name !== name), entry])
    toast.success(`Saved “${name}”.`, 'View saved')
  }

  const deleteView = (id: string) => {
    setSavedViews((current) => current.filter((view) => view.id !== id))
  }

  const items = itemsQuery.data?.items ?? []
  const total = itemsQuery.data?.total ?? 0
  const totalPages = Math.max(1, itemsQuery.data?.total_pages ?? 1)
  const page = itemsQuery.data?.page ?? filters.page
  const watchPendingSku = watchPending ? watchVariables?.sku : undefined

  const filterPanel = (
    <FilterPanel
      filters={filters}
      categories={categories}
      facets={facetsQuery.data}
      savedViews={savedViews}
      activeCount={activeCount}
      onChange={updateFilters}
      onReset={resetFilters}
      onApplyView={applyView}
      onSaveView={saveView}
      onDeleteView={deleteView}
    />
  )

  const goToPage = (next: number) => {
    updateFilters({ page: Math.min(totalPages, Math.max(1, next)) })
    window.scrollTo({ top: 0, behavior: 'smooth' })
  }

  return (
    <PageShell width="wide">
      <StorefrontPageHeader
        title="Market"
        eyebrow={
          <>
            <Store className="size-3.5" aria-hidden /> CS.MONEY order book
          </>
        }
        subtitle={
          total > 0
            ? `${total.toLocaleString('en-US')} tradeable SKUs with live bids, asks, below-Steam deals and instant basket checkout.`
            : 'Browse every listed SKU with live orders, below-Steam deals and instant basket checkout.'
        }
      />

      <div className="flex items-start gap-4">
        <FilterSidebar ariaLabel="Market filters">{filterPanel}</FilterSidebar>

        <div className="min-w-0 flex-1 space-y-4">
          <MarketToolbar
            filters={filters}
            categories={categories}
            facets={facetsQuery.data}
            total={total}
            page={page}
            totalPages={totalPages}
            activeCount={activeCount}
            isFetching={itemsQuery.isFetching}
            openOrdersCount={(openOrders.data?.items ?? []).filter(
              (order) => order.status === 'open' || order.status === 'partially_filled',
            ).length}
            onChange={updateFilters}
            onOpenFilters={() => setFiltersDrawerOpen(true)}
            onOpenOrders={() => setOrdersOpen(true)}
            onOpenAutoBuy={() => setAutoBuyOpen(true)}
          />

          {itemsQuery.isLoading && !itemsQuery.data ? (
            <PageLoadingState label="Loading the Market catalog…" />
          ) : itemsQuery.isError && !itemsQuery.data ? (
            <ErrorState
              error={itemsQuery.error}
              title="Could not load the catalog"
              onRetry={() => void itemsQuery.refetch()}
            />
          ) : itemsQuery.isError ? (
            <ErrorState
              error={itemsQuery.error}
              title="Quote refresh failed — showing the last loaded page"
              onRetry={() => void itemsQuery.refetch()}
              compact
            />
          ) : items.length === 0 ? (
            <EmptyState
              icon={<Store className="size-5" />}
              title="No SKUs match these filters"
              description="Try widening the price range, clearing wear/edition filters or resetting to the full catalog."
              action={
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={resetFilters}
                  leftIcon={<RotateCcw className="size-3.5" />}
                >
                  Reset all filters
                </Button>
              }
            />
          ) : filters.view === 'grid' ? (
            <div
              className={cn(
                'grid grid-cols-2 gap-2.5 transition-opacity sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 min-[1720px]:grid-cols-6',
                itemsQuery.isFetching && 'opacity-75',
              )}
              data-testid="market-grid"
            >
              {items.map((item) => (
                <MarketCard
                  key={item.sku}
                  item={item}
                  watched={watchedSet.has(item.sku)}
                  watchPending={watchPendingSku === item.sku}
                  onToggleWatch={onToggleWatch}
                />
              ))}
            </div>
          ) : (
            <div
              className={cn('space-y-2.5 transition-opacity', itemsQuery.isFetching && 'opacity-75')}
              data-testid="market-list"
            >
              {items.map((item) => (
                <MarketListRow
                  key={item.sku}
                  item={item}
                  watched={watchedSet.has(item.sku)}
                  watchPending={watchPendingSku === item.sku}
                  onToggleWatch={onToggleWatch}
                />
              ))}
            </div>
          )}

          <Pagination
            page={page}
            totalPages={totalPages}
            total={total}
            perPage={filters.perPage}
            itemLabel="SKUs"
            ariaLabel="Catalog pagination"
            disabled={itemsQuery.isFetching}
            onPageChange={goToPage}
          />
        </div>
      </div>

      <section aria-label="Market status" className="space-y-3 border-t border-line pt-4">
        <MarketPulseBar compact />
        <PriceBookStatus />
      </section>

      <FilterDrawer
        open={filtersDrawerOpen}
        onClose={() => setFiltersDrawerOpen(false)}
        title="Market filters"
        total={total}
        totalLabel="results"
        onReset={resetFilters}
      >
        {filterPanel}
      </FilterDrawer>

      <MyOrdersDrawer open={ordersOpen} onClose={() => setOrdersOpen(false)} />
      <AutoBuyRulesDrawer open={autoBuyOpen} onClose={() => setAutoBuyOpen(false)} />
    </PageShell>
  )
}
