import { useCallback, useEffect, useMemo, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { ChevronLeft, ChevronRight, RotateCcw, SlidersHorizontal, Store } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { useBootstrap, useMarketFacets, useMarketItems, useToggleWatchlist, useWatchlist } from '../../hooks/queries'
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
import { Button } from '../../components/ui/Button'
import { Drawer } from '../../components/ui/Drawer'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { useToast } from '../../components/ui/ToastContext'
import { MarketHero } from '../../components/market/MarketHero'
import { MarketPulseBar } from '../../components/market/MarketPulseBar'
import { FilterPanel } from '../../components/market/FilterPanel'
import { MarketCard, MarketListRow } from '../../components/market/MarketCard'
import { MarketToolbar } from '../../components/market/MarketToolbar'
import { PriceBookStatus } from '../../components/market/PriceBookStatus'
import { MyOrdersDrawer } from '../../components/market/MyOrdersDrawer'
import { AutoBuyRulesDrawer } from '../../components/market/AutoBuyRulesDrawer'
import { useMyOrders } from '../../hooks/queries'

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
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-5">
      <MarketHero total={total > 0 ? total : undefined} />
      <MarketPulseBar compact />
      <PriceBookStatus />

      <div className="flex items-start gap-4">
        <aside className="hidden w-[250px] shrink-0 lg:block" aria-label="Market filters">
          <div className="sticky top-[112px] max-h-[calc(100vh-128px)] overflow-y-auto rounded-panel border border-line bg-surface p-3.5">
            {filterPanel}
          </div>
        </aside>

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
            openOrdersCount={(openOrders.data?.items ?? []).filter((order) => order.status === 'open' || order.status === 'partially_filled').length}
            onChange={updateFilters}
            onOpenFilters={() => setFiltersDrawerOpen(true)}
            onOpenOrders={() => setOrdersOpen(true)}
            onOpenAutoBuy={() => setAutoBuyOpen(true)}
          />

          {itemsQuery.isLoading && !itemsQuery.data ? (
            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 min-[1720px]:grid-cols-6">
              {Array.from({ length: 12 }).map((_, index) => (
                <SkeletonCard key={index} />
              ))}
            </div>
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

          {totalPages > 1 && (
            <nav
              aria-label="Catalog pagination"
              className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-line bg-surface px-3 py-2.5"
            >
              <p className="num text-[11px] text-text3">
                Page <span className="text-text2">{page}</span> of{' '}
                <span className="text-text2">{totalPages}</span> · {total.toLocaleString('en-US')} SKUs ·{' '}
                {filters.perPage} per page
              </p>
              <div className="flex items-center gap-1.5">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={page <= 1 || itemsQuery.isFetching}
                  onClick={() => goToPage(1)}
                >
                  First
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={page <= 1 || itemsQuery.isFetching}
                  onClick={() => goToPage(page - 1)}
                  leftIcon={<ChevronLeft className="size-3.5" />}
                >
                  Prev
                </Button>
                <span className="num rounded-control border border-purple/55 bg-purple/20 px-2.5 py-1.5 text-xs font-semibold text-lavender">
                  {page} / {totalPages}
                </span>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={page >= totalPages || itemsQuery.isFetching}
                  onClick={() => goToPage(page + 1)}
                  rightIcon={<ChevronRight className="size-3.5" />}
                >
                  Next
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={page >= totalPages || itemsQuery.isFetching}
                  onClick={() => goToPage(totalPages)}
                >
                  Last
                </Button>
              </div>
            </nav>
          )}
        </div>
      </div>

      <Drawer
        open={filtersDrawerOpen}
        onClose={() => setFiltersDrawerOpen(false)}
        side="bottom"
        title={
          <span className="flex items-center gap-2">
            <SlidersHorizontal className="size-4 text-lavender" aria-hidden /> Market filters
          </span>
        }
        subtitle="Filters apply live and stay synced with the URL"
        bodyClassName="pb-2"
        footer={
          <div className="flex gap-2">
            <Button variant="secondary" fullWidth onClick={resetFilters} leftIcon={<RotateCcw className="size-4" />}>
              Reset
            </Button>
            <Button variant="market" fullWidth onClick={() => setFiltersDrawerOpen(false)}>
              Show {total.toLocaleString('en-US')} results
            </Button>
          </div>
        }
      >
        {filterPanel}
      </Drawer>

      <MyOrdersDrawer open={ordersOpen} onClose={() => setOrdersOpen(false)} />
      <AutoBuyRulesDrawer open={autoBuyOpen} onClose={() => setAutoBuyOpen(false)} />
    </div>
  )
}
