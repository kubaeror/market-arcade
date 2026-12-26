import { useCallback, useEffect, useMemo, useState } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router-dom'
import { RotateCcw, Store } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { CampaignItemView, VaultItemSummary } from '../../api/types'
import { useVaultCart } from '../../context/vaultCart'
import { useBootstrap, useMarketFacets, useToggleWatchlist, useWatchlist } from '../../hooks/queries'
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
import { itemDisplayName } from '../../lib/skuDisplay'
import { dealSectionsFromSources, vaultFallbackSlides } from '../../lib/storefrontData'
import {
  activeVaultFilterCount,
  applyCampaignFilter,
  clearCampaignFilter,
  DEFAULT_VAULT_FILTERS,
  parseVaultFilters,
  vaultFiltersToApiParams,
  vaultFiltersToSearch,
  type VaultFilters,
} from '../../lib/vaultFilters'
import { StorefrontPageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { Button } from '../../components/ui/Button'
import { FilterDrawer, FilterSidebar } from '../../components/ui/Filters'
import { Pagination } from '../../components/ui/Pagination'
import { EmptyState, ErrorState, PageLoadingState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'
import { CampaignCarousel } from '../../components/storefront/CampaignCarousel'
import { DealRow } from '../../components/storefront/DealRow'
import { VaultBuyNowModal, type BuyNowTarget } from '../../components/vault/VaultBuyNowModal'
import { VaultCampaignBanner } from '../../components/vault/VaultCampaignBanner'
import { VaultCard } from '../../components/vault/VaultCard'
import {
  isBulkUnique,
  maxOrderableQty,
  variantLineFor,
} from '../../components/vault/vaultCardHelpers'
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
  const intakeQuery = useVaultIntake({ per_page: 1 })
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

  // Serialize campaign-derived defaults into the URL once per CTA entry. The
  // `campaign_applied` marker then keeps the URL authoritative so a filter the
  // user explicitly clears is never silently re-seeded from campaign metadata.
  useEffect(() => {
    if (!activeCampaign || parsedFilters.campaignApplied) {
      return
    }
    const effective = applyCampaignFilter(parsedFilters, activeCampaign.cta.filter)
    const next = vaultFiltersToSearch({ ...effective, campaignApplied: true })
    setSearchParams(next, { replace: true })
  }, [activeCampaign, parsedFilters, searchParams, setSearchParams])

  const updateFilters = useCallback(
    (patch: Partial<VaultFilters>) => {
      const next: VaultFilters = { ...filters, ...patch }
      if (patch.category !== undefined && patch.category !== '') {
        next.categories = ''
      }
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
  const clearCampaign = () => {
    if (!activeCampaign) {
      return
    }
    setSearchParams(
      vaultFiltersToSearch(clearCampaignFilter(filters, activeCampaign.cta.filter)),
      { replace: true },
    )
  }

  const openCart = () => window.dispatchEvent(new CustomEvent('vault:open-cart'))
  const openQuickBuy = (item: VaultItemSummary, qty = 1) => {
    const orderable = maxOrderableQty(item)
    if (orderable <= 0) {
      return
    }
    setBuyTarget({
      sku: item.sku,
      qty: Math.min(Math.max(1, qty), orderable),
      unitPriceCents: item.sale_cents,
      name: itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku }),
      image: item.image,
      rarityColor: item.rarity_color,
      variantLine: variantLineFor(item),
      bulk: isBulkUnique(item),
    })
  }

  const items = itemsQuery.data?.items ?? []
  const total = itemsQuery.data?.total ?? 0
  const totalPages = Math.max(1, itemsQuery.data?.total_pages ?? 1)
  const page = itemsQuery.data?.page ?? filters.page
  const watchPendingSku = toggleWatch.isPending ? toggleWatch.variables?.sku : undefined
  const saleItems = saleQuery.data?.items ?? []

  const dealSections = useMemo(
    () =>
      dealSectionsFromSources(
        dealsQuery.data?.sections ?? [],
        campaignsQuery.data?.active ?? [],
      ),
    [dealsQuery.data?.sections, campaignsQuery.data?.active],
  )
  const fallbackSlides = useMemo(() => vaultFallbackSlides(dealSections), [dealSections])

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
    <PageShell width="wide">
      <StorefrontPageHeader
        title={
          <>
            VAULT730 <span className="text-lavender-dim">Storefront</span>
          </>
        }
        eyebrow={
          <>
            <Store className="size-3.5" aria-hidden /> Retail Book
          </>
        }
        subtitle={
          total > 0
            ? `${total.toLocaleString('en-US')} SKUs on the shelf · live stock, promos and instant buyback quotes.`
            : 'Curated CS2 skins, cases, capsules and keys with transparent Steam reference discounts.'
        }
      />

      <div className="flex items-start gap-4">
        <FilterSidebar ariaLabel="VAULT730 filters">{filterPanel}</FilterSidebar>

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
            <PageLoadingState label="Loading the VAULT730 catalog…" />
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
                'grid grid-cols-2 gap-2.5 transition-opacity sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 min-[1720px]:grid-cols-6',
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

          <Pagination
            page={page}
            totalPages={totalPages}
            total={total}
            perPage={filters.perPage}
            itemLabel="SKUs"
            ariaLabel="VAULT730 pagination"
            disabled={itemsQuery.isFetching}
            onPageChange={goToPage}
          />

          {itemsQuery.data && (
            <p className="text-center text-micro text-text3">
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
                    {itemDisplayName({ name: saleItems[0].name, base_name: saleItems[0].base_name, sku: saleItems[0].sku })} at {formatUsd(saleItems[0].sale_cents)}
                  </Link>
                </>
              )}
            </p>
          )}
        </div>
      </div>

      <section aria-label="VAULT730 campaigns and deals" className="space-y-4 border-t border-line pt-4">
        <CampaignCarousel
          campaigns={campaignsQuery.data?.active ?? []}
          worldTimeMs={campaignsQuery.data?.world_time_ms ?? worldTimeMs}
          loading={campaignsQuery.isLoading}
          fallback={fallbackSlides}
          onShop={goVaultLink}
          onViewItem={openVaultItem}
          ariaLabel="VAULT730 campaign carousel"
          headingLevel="h2"
          compact
        />

        {activeCampaign && (
          <VaultCampaignBanner
            campaign={activeCampaign}
            filters={filters}
            categories={categories}
            worldTimeMs={worldTimeMs}
            onClear={clearCampaign}
          />
        )}

        <VaultIntakeBar intake={intakeQuery.data} worldTimeMs={worldTimeMs} />

        <FlashDealsStrip items={saleItems} worldTimeMs={worldTimeMs} loading={saleQuery.isLoading} />

        {dealSections.length > 0 && (
          <div className="space-y-6 border-y border-line py-5">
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
      </section>

      <FilterDrawer
        open={filtersOpen}
        onClose={() => setFiltersOpen(false)}
        title="VAULT730 filters"
        total={total}
        totalLabel="results"
        onReset={resetFilters}
      >
        {filterPanel}
      </FilterDrawer>

      <VaultBuyNowModal
        open={buyTarget != null}
        target={buyTarget}
        onClose={() => setBuyTarget(null)}
      />
    </PageShell>
  )
}
