import { useCallback, useMemo, useState } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router-dom'
import { ChevronLeft, ChevronRight, RotateCcw, SlidersHorizontal, Store } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { CampaignItemView, DealSectionView, VaultItemSummary } from '../../api/types'
import { useVaultCart } from '../../context/VaultCartContext'
import {
  useBootstrap,
  useMarketFacets,
  useToggleWatchlist,
  useWatchlist,
} from '../../hooks/queries'
import {
  useVaultCampaigns,
  useVaultDeals,
  useVaultIntake,
  useVaultItems,
} from '../../hooks/vaultQueries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import {
  activeVaultFilterCount,
  applyCampaignFilter,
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
import { CampaignCarousel, type FallbackHeroSlide } from '../../components/storefront/CampaignCarousel'
import { DealRow } from '../../components/storefront/DealRow'
import { VaultBuyNowModal, type BuyNowTarget } from '../../components/vault/VaultBuyNowModal'
import { VaultCampaignBanner } from '../../components/vault/VaultCampaignBanner'
import { VaultCard, maxOrderableQty, variantLineFor } from '../../components/vault/VaultCard'
import { VaultListRow } from '../../components/vault/VaultListRow'
import { VaultFiltersPanel } from '../../components/vault/VaultFiltersPanel'
import { FlashDealsStrip } from '../../components/vault/FlashDealsStrip'
import { VaultIntakeBar } from '../../components/vault/VaultIntakeBar'
import { VaultToolbar } from '../../components/vault/VaultToolbar'

export function VaultPage() {
  const navigate = useNavigate()
  const [searchParams, setSearchParams] = useSearchParams()
  const toast = useToast()
  const bootstrap = useBootstrap()
  const cart = useVaultCart()
  const worldTimeMs = useWorldNow()
  const [filtersOpen, setFiltersOpen] = useState(false)
  const [buyTarget, setBuyTarget] = useState<BuyNowTarget | null>(null)

  const parsedFilters = useMemo(() => parseVaultFilters(searchParams), [searchParams])
  const campaignsQuery = useVaultCampaigns()
  const dealsQuery = useVaultDeals(8)
  const intakeQuery = useVaultIntake()
  const facetsQuery = useMarketFacets()

  const activeCampaign = useMemo(() => {
    if (!parsedFilters.campaign) {
      return null
    }
    const all = [
      ...(campaignsQuery.data?.active ?? []),
      ...(campaignsQuery.data?.upcoming ?? []),
      ...(campaignsQuery.data?.items ?? []),
    ]
    return all.find((campaign) => campaign.id === parsedFilters.campaign) ?? null
  }, [parsedFilters.campaign, campaignsQuery.data])

  const filters = useMemo(
    () => applyCampaignFilter(parsedFilters, activeCampaign?.cta.filter),
    [parsedFilters, activeCampaign],
  )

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

  const dealSections = useMemo<DealSectionView[]>(() => {
    const apiSections = dealsQuery.data?.sections ?? []
    if (apiSections.length > 0) {
      return apiSections.filter((section) => section.items.length > 0)
    }
    return (campaignsQuery.data?.active ?? [])
      .filter((campaign) => campaign.items.length > 0)
      .map((campaign) => ({
        id: `campaign:${campaign.id}`,
        title: campaign.title,
        subtitle: campaign.subtitle,
        badge: campaign.badge,
        kind: campaign.kind,
        theme: campaign.theme,
        accent: campaign.accent,
        gradient: campaign.gradient,
        campaign_id: campaign.id,
        cta: campaign.cta,
        items: campaign.items.slice(0, 8),
        total: campaign.items.length,
      }))
  }, [dealsQuery.data?.sections, campaignsQuery.data?.active])

  const fallbackItems = useMemo<CampaignItemView[]>(
    () => dealSections.flatMap((section) => section.items).slice(0, 3),
    [dealSections],
  )

  const fallbackSlides = useMemo<FallbackHeroSlide[]>(
    () => [
      {
        id: 'vault-fallback-store',
        eyebrow: 'THE HOUSE STOREFRONT',
        title: 'Shop the Vault. Sell back in one click.',
        subtitle:
          'Live retail stock, limited-unit promos and dynamic buyback intake — all settled in Vault Balance with an atomically revalidated cart.',
        badge: 'VAULT730',
        ctaLabel: 'Browse sale shelf',
        ctaLink: '/vault?only_sale=1&sort=discount',
        items: fallbackItems,
      },
      {
        id: 'vault-fallback-sell',
        eyebrow: 'INSTANT BUYBACK',
        title: 'Sell your skins to VAULT730.',
        subtitle:
          'Get a server-quoted buyback offer for unlocked inventory items, with live intake state, remaining stock caps and your daily quota shown upfront.',
        badge: 'INSTANT SELL',
        ctaLabel: 'Open inventory',
        ctaLink: '/inventory',
        accent: '#26ff85',
        gradient: 'linear-gradient(115deg,#1d1330 0%,#4a2bd0 55%,#806cf5 100%)',
        items: fallbackItems,
      },
    ],
    [fallbackItems],
  )

  const filterPanel = (
    <VaultFiltersPanel
      filters={filters}
      categories={categories}
      facets={facetsQuery.data}
      onChange={updateFilters}
      onReset={resetFilters}
    />
  )

  const goToPage = (next: number) => {
    updateFilters({ page: Math.min(totalPages, Math.max(1, next)) })
    window.scrollTo({ top: 0, behavior: 'smooth' })
  }

  const goVaultLink = (link: string) => navigate(link)
  const openVaultItem = (item: CampaignItemView) =>
    navigate(`/vault/${encodeURIComponent(item.sku)}`)

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-5">
      <CampaignCarousel
        campaigns={campaignsQuery.data?.active ?? []}
        worldTimeMs={campaignsQuery.data?.world_time_ms ?? worldTimeMs}
        loading={campaignsQuery.isLoading}
        fallback={fallbackSlides}
        onShop={goVaultLink}
        onViewItem={openVaultItem}
        ariaLabel="VAULT730 campaign carousel"
        headingLevel="h2"
      />

      {activeCampaign && (
        <VaultCampaignBanner
          campaign={activeCampaign}
          worldTimeMs={worldTimeMs}
          onClear={resetFilters}
        />
      )}

      <VaultIntakeBar intake={intakeQuery.data} worldTimeMs={worldTimeMs} />

      <FlashDealsStrip items={saleItems} worldTimeMs={worldTimeMs} loading={saleQuery.isLoading} />

      {dealSections.length > 0 && (
        <div className="space-y-8 border-y border-line py-5">
          {dealSections.map((section) => (
            <DealRow
              key={section.id}
              section={section}
              onShopLink={goVaultLink}
              onViewItem={openVaultItem}
            />
          ))}
        </div>
      )}

      <div className="flex items-start gap-4">
        <aside className="hidden w-60 shrink-0 lg:block" aria-label="VAULT730 filters">
          <div className="sticky top-[112px] max-h-[calc(100vh-128px)] overflow-y-auto rounded-panel border border-line bg-surface p-3.5">
            {filterPanel}
          </div>
        </aside>

        <div className="min-w-0 flex-1 space-y-4">
          <div id="vault-catalog" className="scroll-mt-24">
            <VaultToolbar
              filters={filters}
              categories={categories}
              facets={facetsQuery.data}
              total={total}
              activeCount={activeCount}
              isFetching={itemsQuery.isFetching}
              cartCount={cart.totalUnits}
              onChange={updateFilters}
              onOpenFilters={() => setFiltersOpen(true)}
              onOpenCart={openCart}
            />
          </div>

          {itemsQuery.isLoading && !itemsQuery.data ? (
            <div className="grid grid-cols-1 gap-3 min-[420px]:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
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
                'grid grid-cols-1 gap-3 transition-opacity min-[420px]:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5',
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
              className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-line bg-surface px-3 py-2.5"
            >
              <p className="num text-[11px] text-text3">
                Page <span className="text-text2">{page}</span> of{' '}
                <span className="text-text2">{totalPages}</span> · {total.toLocaleString('en-US')}{' '}
                SKUs · {filters.perPage} per page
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
                <span className="num rounded-control border border-purple/45 bg-purple/20 px-2.5 py-1.5 text-xs font-semibold text-lavender">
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
                  <Link
                    to={`/vault/${encodeURIComponent(saleItems[0].sku)}`}
                    className="text-lavender-dim hover:underline"
                  >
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
            <SlidersHorizontal className="size-4 text-lavender-dim" aria-hidden /> VAULT730 filters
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
