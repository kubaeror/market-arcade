import { useCallback, useMemo, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { ChevronLeft, ChevronRight, RotateCcw, SlidersHorizontal, Store } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { VaultItemSummary } from '../../api/types'
import { useVaultCart } from '../../context/VaultCartContext'
import { useBootstrap, useToggleWatchlist, useWatchlist } from '../../hooks/queries'
import { useVaultIntake, useVaultItems, useVaultPromos } from '../../hooks/vaultQueries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import {
  activeVaultFilterCount,
  DEFAULT_VAULT_FILTERS,
  parseVaultFilters,
  vaultFiltersToApiParams,
  vaultFiltersToSearch,
  type VaultFilters,
} from '../../lib/vaultFilters'
import { Button } from '../../components/ui/Button'
import { Drawer } from '../../components/ui/Drawer'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'
import { VaultBuyNowModal, type BuyNowTarget } from '../../components/vault/VaultBuyNowModal'
import { VaultCard, VaultListRow, maxOrderableQty, variantLineFor } from '../../components/vault/VaultCard'
import { VaultFiltersPanel } from '../../components/vault/VaultFiltersPanel'
import { VaultHero } from '../../components/vault/VaultHero'
import { FlashDealsStrip } from '../../components/vault/FlashDealsStrip'
import { VaultIntakeBar } from '../../components/vault/VaultIntakeBar'
import { VaultToolbar } from '../../components/vault/VaultToolbar'

export function VaultPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const toast = useToast()
  const bootstrap = useBootstrap()
  const cart = useVaultCart()
  const worldTimeMs = useWorldNow()
  const [filtersOpen, setFiltersOpen] = useState(false)
  const [buyTarget, setBuyTarget] = useState<BuyNowTarget | null>(null)

  const filters = useMemo(() => parseVaultFilters(searchParams), [searchParams])
  const updateFilters = useCallback(
    (patch: Partial<VaultFilters>) => {
      const next: VaultFilters = { ...filters, ...patch }
      if (patch.page === undefined) {
        next.page = 1
      }
      setSearchParams(vaultFiltersToSearch(next), { replace: true })
    },
    [filters, setSearchParams],
  )

  const apiParams = useMemo(() => vaultFiltersToApiParams(filters), [filters])
  const debouncedParams = useDebouncedValue(apiParams, 260)
  const itemsQuery = useVaultItems(debouncedParams)
  const saleQuery = useVaultItems({ only_sale: true, sort: 'discount', page: 1, per_page: 60 })
  const promosQuery = useVaultPromos()
  const intakeQuery = useVaultIntake()

  const watchlist = useWatchlist(true)
  const toggleWatch = useToggleWatchlist()
  const watchedSet = useMemo(() => new Set(watchlist.data?.items ?? []), [watchlist.data?.items])

  const onToggleWatch = (sku: string, next: boolean) => {
    if (toggleWatch.isPending) {
      return
    }
    toggleWatch.mutate(
      { sku, watched: next },
      {
        onSuccess: (data) => {
          toast.success(
            (data.toggle?.watched ?? next)
              ? 'Added to your watchlist.'
              : 'Removed from your watchlist.',
            'Watchlist',
          )
        },
        onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
      },
    )
  }

  const categories = bootstrap.data?.categories ?? []
  const activeCount = activeVaultFilterCount(filters)
  const resetFilters = () => {
    setSearchParams(
      vaultFiltersToSearch({ ...DEFAULT_VAULT_FILTERS, view: filters.view }),
      { replace: true },
    )
  }
  const openCart = () => window.dispatchEvent(new CustomEvent('vault:open-cart'))
  const openQuickBuy = (item: VaultItemSummary) => {
    if (maxOrderableQty(item) <= 0) {
      return
    }
    setBuyTarget({
      sku: item.sku,
      qty: 1,
      unitPriceCents: item.sale_cents,
      name: item.name,
      image: item.image,
      rarityColor: item.rarity_color,
      variantLine: variantLineFor(item),
    })
  }

  const items = itemsQuery.data?.items ?? []
  const total = itemsQuery.data?.total ?? 0
  const totalPages = Math.max(1, itemsQuery.data?.total_pages ?? 1)
  const page = itemsQuery.data?.page ?? filters.page
  const watchPendingSku = toggleWatch.isPending ? toggleWatch.variables?.sku : undefined
  const saleItems = saleQuery.data?.items ?? []

  const filterPanel = (
    <VaultFiltersPanel
      filters={filters}
      categories={categories}
      onChange={updateFilters}
      onReset={resetFilters}
    />
  )

  const goToPage = (next: number) => {
    updateFilters({ page: Math.min(totalPages, Math.max(1, next)) })
    window.scrollTo({ top: 0, behavior: 'smooth' })
  }

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <VaultHero
        promos={promosQuery.data?.items ?? []}
        saleItems={saleItems}
        worldTimeMs={worldTimeMs}
        loading={promosQuery.isLoading || saleQuery.isLoading}
      />

      <VaultIntakeBar intake={intakeQuery.data} worldTimeMs={worldTimeMs} />

      <FlashDealsStrip
        items={saleItems}
        worldTimeMs={worldTimeMs}
        loading={saleQuery.isLoading}
      />

      <div className="flex items-start gap-5">
        <aside className="hidden w-64 shrink-0 lg:block" aria-label="VAULT730 filters">
          <div className="panel-surface sticky top-[120px] max-h-[calc(100vh-136px)] overflow-y-auto p-4">
            {filterPanel}
          </div>
        </aside>

        <div className="min-w-0 flex-1 space-y-4">
          <VaultToolbar
            filters={filters}
            categories={categories}
            total={total}
            activeCount={activeCount}
            isFetching={itemsQuery.isFetching}
            cartCount={cart.totalUnits}
            onChange={updateFilters}
            onOpenFilters={() => setFiltersOpen(true)}
            onOpenCart={openCart}
          />

          {itemsQuery.isLoading && !itemsQuery.data ? (
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
              {Array.from({ length: 10 }).map((_, index) => (
                <SkeletonCard key={index} />
              ))}
            </div>
          ) : itemsQuery.isError && !itemsQuery.data ? (
            <ErrorState
              error={itemsQuery.error}
              title="Could not load the VAULT730 catalog"
              onRetry={() => void itemsQuery.refetch()}
            />
          ) : itemsQuery.isError ? (
            <ErrorState
              error={itemsQuery.error}
              title="Quote refresh failed — showing the last loaded shelf"
              onRetry={() => void itemsQuery.refetch()}
              compact
            />
          ) : items.length === 0 ? (
            <EmptyState
              icon={<Store className="size-5" />}
              title="No Vault SKUs match these filters"
              description="Try clearing the discount threshold, intake state, or price range. Sale promos and stock are refreshed from the live world."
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
                'grid grid-cols-1 gap-3 transition-opacity sm:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5',
                itemsQuery.isFetching && 'opacity-75',
              )}
              data-testid="vault-grid"
            >
              {items.map((item) => (
                <VaultCard
                  key={item.sku}
                  item={item}
                  watched={watchedSet.has(item.sku)}
                  watchPending={watchPendingSku === item.sku}
                  onToggleWatch={onToggleWatch}
                  worldTimeMs={worldTimeMs}
                  onQuickBuy={openQuickBuy}
                />
              ))}
            </div>
          ) : (
            <div
              className={cn('space-y-2.5 transition-opacity', itemsQuery.isFetching && 'opacity-75')}
              data-testid="vault-list"
            >
              {items.map((item) => (
                <VaultListRow
                  key={item.sku}
                  item={item}
                  watched={watchedSet.has(item.sku)}
                  watchPending={watchPendingSku === item.sku}
                  onToggleWatch={onToggleWatch}
                  worldTimeMs={worldTimeMs}
                  onQuickBuy={openQuickBuy}
                />
              ))}
            </div>
          )}

          {totalPages > 1 && (
            <nav
              aria-label="VAULT730 pagination"
              className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-line bg-surface/60 px-3 py-2.5"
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
                  onClick={() => goToPage(page - 1)}
                  leftIcon={<ChevronLeft className="size-3.5" />}
                >
                  Prev
                </Button>
                <span className="num rounded-control border border-gold/30 bg-gold/10 px-2.5 py-1.5 text-xs font-semibold text-gold">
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
              </div>
            </nav>
          )}

          {itemsQuery.data && (
            <p className="text-center text-[10px] text-text3">
              Prices include promoted stock caps and viewer difficulty pricing. Vault Balance settles
              retail purchases; buyback quotes are subject to dynamic intake and daily quota.
              {saleItems.length > 0 && (
                <>
                  {' '}
                  Hot deal:{' '}
                  <Link to={`/vault/${encodeURIComponent(saleItems[0].sku)}`} className="text-gold hover:underline">
                    {saleItems[0].name} at {formatUsd(saleItems[0].sale_cents)}
                  </Link>
                </>
              )}
            </p>
          )}
        </div>
      </div>

      <Drawer
        open={filtersOpen}
        onClose={() => setFiltersOpen(false)}
        side="bottom"
        title={
          <span className="flex items-center gap-2">
            <SlidersHorizontal className="size-4 text-gold" aria-hidden /> VAULT730 filters
          </span>
        }
        subtitle="Filters apply live and stay synced with the URL"
        bodyClassName="pb-2"
        footer={
          <div className="flex gap-2">
            <Button
              variant="secondary"
              fullWidth
              onClick={resetFilters}
              leftIcon={<RotateCcw className="size-4" />}
            >
              Reset
            </Button>
            <Button variant="primary" fullWidth onClick={() => setFiltersOpen(false)}>
              Show {total.toLocaleString('en-US')} results
            </Button>
          </div>
        }
      >
        {filterPanel}
      </Drawer>

      <VaultBuyNowModal
        open={buyTarget != null}
        target={buyTarget}
        onClose={() => setBuyTarget(null)}
      />
    </div>
  )
}
