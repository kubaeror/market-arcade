import { Link } from 'react-router-dom'
import { ArrowLeft, ChevronRight, History, ShoppingCart } from 'lucide-react'

import type { VaultItemDetail } from '../../api/types'
import { Button } from '../../components/ui/Button'
import { Badge } from '../../components/ui/Badge'
import { Panel } from '../../components/ui/Card'
import { PriceAlertControl } from '../../components/market/PriceAlertControl'
import { VaultDetailHero } from '../../components/vault/VaultDetailHero'
import { VaultDetailSidePanels } from '../../components/vault/VaultDetailSidePanels'
import { VaultInstanceList } from '../../components/vault/VaultInstanceList'
import { VaultPriceHistoryChart } from '../../components/vault/VaultPriceHistoryChart'
import { VaultRecentTradesPanel } from '../../components/vault/VaultRecentTradesPanel'
import { isBulkPurchasable } from '../../components/vault/vaultCardHelpers'
import { SimilarVaultItems } from './SimilarVaultItems'
import type { VaultDetailPageModel } from './useVaultDetailPage'

export function VaultDetailContent({
  page,
  detail,
}: {
  page: VaultDetailPageModel
  detail: VaultItemDetail
}) {
  const {
    worldTimeMs,
    cart,
    watchlist,
    toggleWatch,
    displayName,
    watched,
    variantLine,
    discount,
    orderable,
    effectiveQty,
    setQty,
    blocked,
    sellDisabledReason,
    quota,
    quotaReset,
    categoryStatus,
    promo,
    promoProgress,
    ownedUnits,
    setSellOpen,
    onToggleWatch,
    addStackToCart,
    buyStackNow,
    addInstanceToCart,
    buyInstanceNow,
    buyInstancesNow,
    notifyWatch,
    quickBuy,
  } = page

  return (
    <>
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
        onQuickBuy={quickBuy}
      />
    </>
  )
}
