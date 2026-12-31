import { isApiError } from '../../api/client'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { Panel } from '../../components/ui/Card'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { PageShell } from '../../components/layout/PageShell'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { MarketChartPanel } from '../../components/market/MarketChartPanel'
import { RfqPanel } from '../../components/market/RfqPanel'
import { SorPreviewPanel } from '../../components/market/SorPreviewPanel'
import { DEFAULT_MARKET_ORDER_PROFILE } from '../../lib/marketProfile'
import { MarketDetailHero } from './MarketDetailHero'
import { MarketDetailOrderPanel } from './MarketDetailOrderPanel'
import { AdvancedMarketSection, MarketDetailDrawers } from './MarketDetailTicket'
import { SimilarItems } from './marketDetailParts'
import { useMarketDetailPage } from './useMarketDetailPage'

export function MarketDetailPage() {
  const model = useMarketDetailPage()
  const {
    detailQuery,
    detail,
    view,
    watchlist,
    toggleWatch,
    watched,
    ordersOpen,
    setOrdersOpen,
    autoBuyOpen,
    setAutoBuyOpen,
    tab,
    setTab,
    ticketPrefill,
    advancedSectionRef,
    initialTicketMode,
    initialTicketSide,
    openOrderTicket,
    handleDepthSelect,
    handleToggleWatch,
    addToBasket,
  } = model

  if (detailQuery.isLoading && !detail) {
    return (
      <PageShell width="wide">
        <Skeleton className="h-4 w-48" />
        <div className="panel-surface grid gap-6 p-5 md:grid-cols-[320px_1fr]">
          <Skeleton className="aspect-square w-full rounded-xl" />
          <div className="space-y-3">
            <Skeleton className="h-5 w-40" />
            <Skeleton className="h-9 w-2/3" />
            <Skeleton className="h-4 w-1/2" />
            <Skeleton className="mt-6 h-10 w-56" />
            <Skeleton className="h-10 w-72" />
          </div>
        </div>
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_360px]">
          <div className="space-y-4">
            <Panel title="Loading chart"><Skeleton className="h-[280px] w-full" /></Panel>
          </div>
          <Panel title="Order ticket"><SkeletonRows rows={8} label="Loading order ticket…" /></Panel>
        </div>
      </PageShell>
    )
  }

  if (detailQuery.isError || !detail || !view) {
    const errorCode = isApiError(detailQuery.error) ? detailQuery.error.code : null
    const notFound = errorCode === 'sku_not_found'
    const notTradable = errorCode === 'item_not_tradable'
    return (
      <PageShell width="wide">
        {notFound || notTradable ? (
          <EmptyState
            title={notTradable ? 'This item is not tradable on the Market' : 'SKU not found'}
            description={
              notTradable
                ? 'Keys, collectibles and souvenir-only stickers are not listed on the Market. Keys remain purchasable in VAULT730 at normal price.'
                : "That market SKU does not exist in this world's catalog. It may have been mistyped or belong to a newer catalog version."
            }
            action={
              <ButtonLink to="/market" variant="market" size="sm">
                Back to Market
              </ButtonLink>
            }
          />
        ) : (
          <ErrorState
            error={detailQuery.error}
            title="Could not load item detail"
            onRetry={() => void detailQuery.refetch()}
          />
        )}
      </PageShell>
    )
  }

  return (
    <PageShell width="wide">
      <MarketDetailHero
        detail={detail}
        view={view}
        watched={watched}
        toggleWatchPending={toggleWatch.isPending}
        onToggleWatch={handleToggleWatch}
        onAddToBasket={addToBasket}
        onAutoBuy={() => setAutoBuyOpen(true)}
      />

      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_360px]">
        <div className="min-w-0 space-y-4">
          <MarketChartPanel sku={detail.sku} referencePriceCents={view.reference} />
          <RfqPanel
            sku={detail.sku}
            profile={detail.order_profile ?? DEFAULT_MARKET_ORDER_PROFILE}
          />
          <SorPreviewPanel sku={detail.sku} />
          <SimilarItems
            detail={detail}
            watchedSet={new Set(watchlist.data?.items ?? [])}
            watchPending={toggleWatch.isPending ? toggleWatch.variables?.sku : undefined}
            onToggleWatch={handleToggleWatch}
          />
        </div>

        <div className="min-w-0 space-y-4 lg:sticky lg:top-[var(--shell-sticky-top)]">
          <MarketDetailOrderPanel
            detail={detail}
            view={view}
            onAddToBasket={addToBasket}
            onOpenOrders={() => setOrdersOpen(true)}
            onOpenOrderTicket={openOrderTicket}
            onDepthSelect={handleDepthSelect}
          />
        </div>
      </div>

      <AdvancedMarketSection
        detail={detail}
        view={view}
        tab={tab}
        onTabChange={setTab}
        advancedSectionRef={advancedSectionRef}
        ticketPrefill={ticketPrefill}
        initialTicketMode={initialTicketMode}
        initialTicketSide={initialTicketSide}
        onDepthSelect={handleDepthSelect}
      />

      <MarketDetailDrawers
        ordersOpen={ordersOpen}
        autoBuyOpen={autoBuyOpen}
        onCloseOrders={() => setOrdersOpen(false)}
        onCloseAutoBuy={() => setAutoBuyOpen(false)}
        detail={detail}
        displayName={view.displayName}
      />
    </PageShell>
  )
}
