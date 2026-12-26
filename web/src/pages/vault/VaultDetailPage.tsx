import { useMemo, useState } from 'react'
import { Link, useParams } from 'react-router-dom'
import { ArrowLeft, ChevronRight, History, ShoppingCart } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type { VaultInstanceSummary } from '../../api/types'
import { useVaultCart } from '../../context/vaultCart'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useToggleWatchlist, useWatchlist } from '../../hooks/queries'
import { useVaultIntake, useVaultItemDetail, useVaultItems } from '../../hooks/vaultQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { floatDisplayText } from '../../lib/floatView'
import { itemDisplayName } from '../../lib/skuDisplay'
import { buybackBlockedReason, isBuybackBlocked, promotionProgress } from '../../lib/vault'
import { sellCandidateFromInventory } from '../../lib/sell'
import { NON_TRADABLE_REASON, isItemTradable } from '../../lib/tradability'
import { isAvailableForNonMarket } from '../../lib/locks'
import { PageShell } from '../../components/layout/PageShell'
import { Button } from '../../components/ui/Button'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { Badge } from '../../components/ui/Badge'
import { Panel } from '../../components/ui/Card'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'
import { VaultBuyNowModal, type BuyNowTarget } from '../../components/vault/VaultBuyNowModal'
import { PriceAlertControl } from '../../components/market/PriceAlertControl'
import { VaultDetailHero } from '../../components/vault/VaultDetailHero'
import { VaultDetailSidePanels } from '../../components/vault/VaultDetailSidePanels'
import { VaultInstanceList } from '../../components/vault/VaultInstanceList'
import { VaultPriceHistoryChart } from '../../components/vault/VaultPriceHistoryChart'
import { VaultRecentTradesPanel } from '../../components/vault/VaultRecentTradesPanel'
import { SellToVaultModal } from '../../components/vault/SellToVaultModal'
import {
  isBulkPurchasable,
  isBulkUnique,
  maxOrderableQty,
  vaultCartLineKind,
  vaultVariantLine,
} from '../../components/vault/vaultCardHelpers'
import { VaultCard } from '../../components/vault/VaultCard'

function instanceVariantLine(instance: VaultInstanceSummary): string {
  const floatText = floatDisplayText({
    floatless: instance.floatless,
    float_micro: instance.float_micro,
  })
  return [
    wearLabel(instance.wear),
    editionLabel(instance.edition),
    floatText ? `float ${floatText}` : null,
  ]
    .filter(Boolean)
    .join(' · ')
}

export function VaultDetailPage() {
  const { sku } = useParams<{ sku: string }>()
  const detailQuery = useVaultItemDetail(sku)
  const intakeQuery = useVaultIntake({ per_page: 1 })
  const worldTimeMs = useWorldNow()
  const cart = useVaultCart()
  const toast = useToast()
  const watchlist = useWatchlist(true)
  const toggleWatch = useToggleWatchlist()
  const inventoryQuery = useInventoryList(
    { group_by: 'none', search: sku ?? '' },
    Boolean(sku),
  )
  const [qty, setQty] = useState(1)
  const [buyTarget, setBuyTarget] = useState<BuyNowTarget | null>(null)
  const [sellOpen, setSellOpen] = useState(false)

  useResetOnChange(sku, () => {
    setQty(1)
  })

  const detail = detailQuery.data
  const ownedEntries = useMemo(
    () =>
      (inventoryQuery.data?.items ?? []).filter((item) => item.sku === (detail?.sku ?? sku ?? '')),
    [inventoryQuery.data?.items, detail?.sku, sku],
  )
  const sellCandidates = useMemo(
    () => ownedEntries.map(sellCandidateFromInventory),
    [ownedEntries],
  )
  const sellableCandidates = useMemo(
    () =>
      sellCandidates.filter(
        (candidate) =>
          isAvailableForNonMarket(candidate, worldTimeMs) && isItemTradable(candidate),
      ),
    [sellCandidates, worldTimeMs],
  )
  const ownedUnits = useMemo(
    () => sellCandidates.reduce((sum, candidate) => sum + candidate.available, 0),
    [sellCandidates],
  )

  if (detailQuery.isLoading && !detail) {
    return (
      <PageShell width="wide">
        <Skeleton className="h-4 w-48" />
        <div className="panel-surface grid gap-6 p-5 md:grid-cols-[300px_1fr]">
          <Skeleton className="aspect-square w-full rounded-xl" />
          <div className="space-y-3">
            <Skeleton className="h-5 w-40" />
            <Skeleton className="h-9 w-2/3" />
            <Skeleton className="h-4 w-1/2" />
            <Skeleton className="mt-6 h-10 w-56" />
          </div>
        </div>
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_360px]">
          <Panel title="Loading price history">
            <Skeleton className="h-[240px] w-full" />
          </Panel>
          <Panel title="Loading intake">
            <SkeletonRows rows={6} label="Loading VAULT730 item detail…" />
          </Panel>
        </div>
      </PageShell>
    )
  }

  if (detailQuery.isError || !detail) {
    const errorCode =
      isApiError(detailQuery.error) ? detailQuery.error.code : null
    const notFound = errorCode === 'sku_not_found'
    const notTradable = errorCode === 'item_not_tradable'
    return (
      <PageShell width="wide">
        {notFound || notTradable ? (
          <EmptyState
            title={
              notTradable
                ? 'This item is not available in VAULT730'
                : 'SKU not found on the VAULT730 shelf'
            }
            description={
              notTradable
                ? 'This SKU is not part of the VAULT730 retail or trading catalog.'
                : "That SKU does not exist in this world's catalog. It may have been mistyped or belong to a newer catalog version."
            }
            action={
              <ButtonLink to="/vault" variant="primary" size="sm">
                Back to VAULT730
              </ButtonLink>
            }
          />
        ) : (
          <ErrorState
            error={detailQuery.error}
            title="Could not load VAULT730 item detail"
            onRetry={() => void detailQuery.refetch()}
          />
        )}
      </PageShell>
    )
  }

  const displayName = itemDisplayName({ name: detail.name, base_name: detail.base_name, sku: detail.sku })
  const watched = (watchlist.data?.items ?? []).includes(detail.sku)
  const variantLine = vaultVariantLine(detail)
  const discount = detail.discount_vs_reference_bps
  const orderable = maxOrderableQty(detail)
  const effectiveQty = Math.min(Math.max(1, qty), Math.max(1, orderable))
  const soldOut = orderable <= 0
  const blocked = isBuybackBlocked(detail.intake_state, detail.category_state)
  const blockedReason = buybackBlockedReason(detail.intake_state, detail.category_state)
  const sellDisabledReason = !isItemTradable(detail)
    ? NON_TRADABLE_REASON
    : blockedReason ??
      (sellableCandidates.length === 0 ? 'All owned copies are locked on Vault/Trade or listed in open orders.' : null)
  const quota = detail.quota ?? intakeQuery.data?.user_quota ?? null
  const quotaReset = detail.quota?.reset_at_ms ?? intakeQuery.data?.quota_reset_at_ms ?? null
  const categoryStatus = intakeQuery.data?.categories.find(
    (category) => category.category === detail.category,
  )
  const promo = isItemTradable(detail) ? detail.promo : null
  const promoProgress = promo ? promotionProgress(promo.qty_sold, promo.qty_limit) : 0

  const onToggleWatch = (targetSku: string, next: boolean) => {
    if (toggleWatch.isPending) {
      return
    }
    toggleWatch.mutate(
      { sku: targetSku, watched: next },
      {
        onSuccess: (data) =>
          toast.success(
            (data.toggle?.watched ?? next)
              ? 'Added to your watchlist.'
              : 'Removed from your watchlist.',
            'Watchlist',
          ),
        onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
      },
    )
  }

  const addStackToCart = () => {
    if (soldOut) {
      return
    }
    cart.addStack({
      sku: detail.sku,
      kind: vaultCartLineKind(detail),
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine,
      unitPriceCents: detail.sale_cents,
      stockLimit: orderable,
      promoId: promo?.id ?? null,
      qty: effectiveQty,
    })
    toast.success(
      `${displayName} ×${effectiveQty} added to your VAULT730 cart.`,
      'Added to cart',
    )
  }

  const buyStackNow = () => {
    if (soldOut) {
      return
    }
    setBuyTarget({
      sku: detail.sku,
      qty: effectiveQty,
      unitPriceCents: detail.sale_cents,
      expectedGeneration: detail.offer_generation ?? null,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine,
      bulk: isBulkUnique(detail),
    })
  }

  const addInstanceToCart = (instance: VaultInstanceSummary) => {
    cart.addInstance({
      sku: detail.sku,
      instanceId: instance.id,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine: instanceVariantLine(instance),
      unitPriceCents: instance.sale_cents,
      promoId: isItemTradable(detail) ? instance.promo_id : null,
      offerId: instance.offer_id ?? null,
      expectedGeneration: detail.offer_generation ?? null,
    })
    const floatText = floatDisplayText({
      floatless: instance.floatless,
      float_micro: instance.float_micro,
    })
    toast.success(
      `${displayName}${floatText ? ` (${floatText})` : ''} added to your VAULT730 cart.`,
      'Added to cart',
    )
  }

  const buyInstanceNow = (instance: VaultInstanceSummary) => {
    setBuyTarget({
      sku: detail.sku,
      instanceId: instance.id,
      qty: 1,
      unitPriceCents: instance.sale_cents,
      offerId: instance.offer_id ?? null,
      expectedGeneration: detail.offer_generation ?? null,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine: instanceVariantLine(instance),
    })
  }

  const buyInstancesNow = (selected: VaultInstanceSummary[]) => {
    if (selected.length === 0) {
      return
    }
    const lines = selected.map((instance) => ({
      sku: detail.sku,
      instanceId: instance.id,
      qty: 1,
      unitPriceCents: instance.sale_cents,
      offerId: instance.offer_id ?? null,
      expectedGeneration: detail.offer_generation ?? null,
      variantLine: instanceVariantLine(instance),
      name: displayName,
    }))
    setBuyTarget({
      sku: detail.sku,
      instanceId: selected.length === 1 ? selected[0]!.id : null,
      qty: selected.length,
      unitPriceCents: selected[0]?.sale_cents ?? detail.sale_cents,
      offerId: selected.length === 1 ? (selected[0]?.offer_id ?? null) : null,
      expectedGeneration: detail.offer_generation ?? null,
      name: displayName,
      image: detail.image,
      rarityColor: detail.rarity_color,
      variantLine: lines[0]?.variantLine ?? variantLine,
      lines,
    })
  }

  const notifyWatch = () => {
    if (toggleWatch.isPending || watched) {
      return
    }
    onToggleWatch(detail.sku, true)
  }

  return (
    <PageShell width="wide">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-micro text-text3">
        <Link to="/vault" className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender">
          <ArrowLeft className="size-3.5" aria-hidden /> VAULT730
        </Link>
        <ChevronRight className="size-3" aria-hidden />
        <Link
          to={`/vault?category=${encodeURIComponent(detail.category)}`}
          className="transition-colors hover:text-lavender"
        >
          {detail.category_name}
        </Link>
        {detail.collection_name && (
          <>
            <ChevronRight className="size-3" aria-hidden />
            <Link
              to={`/vault?collection=${encodeURIComponent(detail.collection ?? '')}`}
              className="transition-colors hover:text-lavender"
            >
              {detail.collection_name}
            </Link>
          </>
        )}
        <ChevronRight className="size-3" aria-hidden />
        <span className="max-w-[260px] truncate text-text2">{displayName}</span>
        <Button
          variant="primary"
          size="sm"
          className="ml-auto"
          onClick={() => window.dispatchEvent(new CustomEvent('vault:open-cart'))}
          leftIcon={<ShoppingCart className="size-3.5" />}
        >
          Cart ({cart.totalUnits})
        </Button>
      </nav>

      <div className="flex justify-end">
        <PriceAlertControl sku={detail.sku} displayName={displayName} />
      </div>
      <VaultDetailHero
        detail={detail}
        promo={promo}
        promoProgress={promoProgress}
        discount={discount}
        variantLine={variantLine}
        worldTimeMs={worldTimeMs}
        watched={watched}
        watchPending={toggleWatch.isPending}
        onToggleWatch={onToggleWatch}
        orderable={orderable}
        effectiveQty={effectiveQty}
        onQtyChange={setQty}
        onAddStackToCart={addStackToCart}
        onBuyStackNow={buyStackNow}
        ownedUnits={ownedUnits}
        sellDisabledReason={sellDisabledReason}
        onOpenSell={() => setSellOpen(true)}
        blocked={blocked}
        onNotifyWatch={notifyWatch}
      />

      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_360px]">
        <div className="min-w-0 space-y-4">
          {!isBulkPurchasable(detail) && (
            <Panel
              title="Available unique instances"
              subtitle="Each instance is a separate retail item with its own float, pattern, stickers and price"
              tone="brand"
              action={
                <Badge tone="lavender">
                  {detail.instances.length} available
                </Badge>
              }
            >
              <VaultInstanceList
                detail={detail}
                instances={detail.instances}
                onAdd={addInstanceToCart}
                onBuy={buyInstanceNow}
                onBuyMany={buyInstancesNow}
              />
            </Panel>
          )}

          <Panel
            title="Vault price history"
            subtitle="Sale, buyback and FVM points against the simulated Steam reference"
            icon={<History className="size-4" />}
            tone="brand"
            action={
              <Badge tone="neutral">
                {detail.history.length} point{detail.history.length === 1 ? '' : 's'}
              </Badge>
            }
          >
            <VaultPriceHistoryChart
              history={detail.history}
              referencePriceCents={detail.reference_price_cents}
              fvmCents={detail.fvm_cents}
            />
          </Panel>

          <VaultRecentTradesPanel trades={detail.recent_trades} />
        </div>

        <div className="min-w-0 space-y-4 lg:sticky lg:top-[var(--shell-sticky-top)]">
          <VaultDetailSidePanels
            detail={detail}
            quota={quota}
            quotaReset={quotaReset}
            worldTimeMs={worldTimeMs}
            categoryStatus={categoryStatus}
          />
        </div>
      </div>

      <SimilarVaultItems
        sku={detail.sku}
        category={detail.category}
        collection={detail.collection}
        watchedSet={new Set(watchlist.data?.items ?? [])}
        watchPending={toggleWatch.isPending ? toggleWatch.variables?.sku : undefined}
        onToggleWatch={onToggleWatch}
        worldTimeMs={worldTimeMs}
        onQuickBuy={(item, qty = 1) => {
          if (maxOrderableQty(item) <= 0) {
            return
          }
          setBuyTarget({
            sku: item.sku,
            qty: Math.min(Math.max(1, qty), maxOrderableQty(item)),
            unitPriceCents: item.sale_cents,
            name: item.name,
            image: item.image,
            rarityColor: item.rarity_color,
            variantLine: vaultVariantLine(item),
            bulk: isBulkUnique(item),
          })
        }}
      />

      <VaultBuyNowModal
        open={buyTarget != null}
        target={buyTarget}
        onClose={() => setBuyTarget(null)}
      />
      <SellToVaultModal
        open={sellOpen}
        onClose={() => setSellOpen(false)}
        candidates={sellCandidates}
        initialSelection={sellableCandidates.map((candidate) => ({
          key: candidate.key,
          qty: candidate.available,
        }))}
        tierMultiplierBps={detail.quote.tier_multiplier_bps}
        reserveMultiplierBps={detail.quote.reserve_multiplier_bps}
        bidLevels={detail.bid_levels}
        offerGeneration={detail.offer_generation}
        offerExpiresAtMs={detail.offer_expires_at_ms}
        worldTimeMs={worldTimeMs}
      />
    </PageShell>
  )
}


function SimilarVaultItems({
  sku,
  category,
  collection,
  watchedSet,
  watchPending,
  onToggleWatch,
  worldTimeMs,
  onQuickBuy,
}: {
  sku: string
  category: string
  collection: string | null
  watchedSet: Set<string>
  watchPending?: string
  onToggleWatch: (sku: string, next: boolean) => void
  worldTimeMs: number
  onQuickBuy: (item: import('../../api/types').VaultItemSummary, qty?: number) => void
}) {
  const query = useVaultItems({
    category,
    collection: collection ?? undefined,
    per_page: 9,
    sort: 'discount',
  })
  const items = (query.data?.items ?? []).filter((item) => item.sku !== sku).slice(0, 6)
  if (items.length === 0) {
    return null
  }
  return (
    <section aria-label="Similar items" className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-[18px] font-bold tracking-tight text-white">Similar items</h2>
        <Link
          to={`/vault?category=${encodeURIComponent(category)}`}
          className="text-micro font-semibold text-lavender hover:underline"
        >
          View all
        </Link>
      </div>
      <div className="flex gap-2.5 overflow-x-auto pb-2 scrollbar-none">
        {items.map((item) => (
          <div key={item.sku} className="w-[168px] shrink-0 sm:w-[176px]">
            <VaultCard
              item={item}
              watched={watchedSet.has(item.sku)}
              watchPending={watchPending === item.sku}
              onToggleWatch={onToggleWatch}
              worldTimeMs={worldTimeMs}
              onQuickBuy={onQuickBuy}
            />
          </div>
        ))}
      </div>
    </section>
  )
}
