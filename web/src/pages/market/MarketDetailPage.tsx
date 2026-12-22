import { Link, useParams, useSearchParams } from 'react-router-dom'
import {
  ArrowLeft,
  ChevronRight,
  History,
  ListOrdered,
  ShoppingBasket,
  Sparkles,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import {
  useMarketDetail,
  useToggleWatchlist,
  useWatchlist,
} from '../../hooks/queries'
import { useBasket } from '../../context/basket'
import { cn } from '../../lib/cn'
import { editionLabel } from '../../lib/catalogFacets'
import { formatDiscountBps, formatPercentBps, formatUsd } from '../../lib/format'
import { Badge, RarityPill } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { buttonClasses } from '../../components/ui/buttonClasses'
import { Panel } from '../../components/ui/Card'
import { ItemImage } from '../../components/ui/ItemImage'
import { RarityBar } from '../../components/ui/RarityBar'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Sparkline } from '../../components/ui/Sparkline'
import { useToast } from '../../components/ui/ToastContext'
import { ChangeBadge } from '../../components/ui/Usd'
import { MarketChartPanel } from '../../components/market/MarketChartPanel'
import { MarketPulseBar } from '../../components/market/MarketPulseBar'
import {
  ConsensusWidget,
  DemandWidget,
  MarketBadges,
  PriceStatsPanel,
} from '../../components/market/MarketWidgets'
import { MyOrdersDrawer } from '../../components/market/MyOrdersDrawer'
import { OrderBookPanel } from '../../components/market/OrderBookPanel'
import { RecentTradesPanel } from '../../components/market/RecentTradesPanel'
import { PriceAlertControl } from '../../components/market/PriceAlertControl'
import { PriceFlash } from '../../components/ui/PriceFlash'
import { WatchlistButton } from '../../components/market/WatchlistButton'
import { OrderTicket, type TicketMode } from '../../components/market/ticket/OrderTicket'
import { useState, type ReactNode } from 'react'

export function MarketDetailPage() {
  const { sku } = useParams<{ sku: string }>()
  const [searchParams] = useSearchParams()
  const detailQuery = useMarketDetail(sku)
  const watchlist = useWatchlist(true)
  const toggleWatch = useToggleWatchlist()
  const basket = useBasket()
  const toast = useToast()
  const [ordersOpen, setOrdersOpen] = useState(false)

  const ticketParam = searchParams.get('ticket')
  const initialTicketMode: TicketMode | undefined =
    ticketParam === 'limit' || ticketParam === 'market' || ticketParam === 'ladder' || ticketParam === 'iceberg'
      ? ticketParam
      : undefined
  const sideParam = searchParams.get('side')
  const initialTicketSide = sideParam === 'sell' ? 'sell' : sideParam === 'buy' ? 'buy' : undefined
  const detail = detailQuery.data
  const watched = (watchlist.data?.items ?? []).includes(sku ?? '')

  if (detailQuery.isLoading && !detail) {
    return (
      <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-5 lg:px-6">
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
            <Panel title="Loading stats"><SkeletonRows rows={4} /></Panel>
            <Panel title="Loading chart"><Skeleton className="h-[280px] w-full" /></Panel>
          </div>
          <Panel title="Order ticket"><SkeletonRows rows={8} /></Panel>
        </div>
      </div>
    )
  }

  if (detailQuery.isError || !detail) {
    const notFound = isApiError(detailQuery.error) && detailQuery.error.code === 'sku_not_found'
    return (
      <div className="mx-auto max-w-3xl px-4 py-10 lg:px-6">
        {notFound ? (
          <EmptyState
            title="SKU not found"
            description="That market SKU does not exist in this world's catalog. It may have been mistyped or belong to a newer catalog version."
            action={
              <Link to="/market" className={buttonClasses('market', 'sm')}>
                Back to Market
              </Link>
            }
          />
        ) : (
          <ErrorState
            error={detailQuery.error}
            title="Could not load item detail"
            onRetry={() => void detailQuery.refetch()}
          />
        )}
      </div>
    )
  }

  const bestAsk = detail.best_ask_cents
  const bestBid = detail.best_bid_cents
  const variantLine = [detail.wear_name, editionLabel(detail.edition)].filter(Boolean).join(' · ')
  const currentVariantSku = detail.variants.find((variant) => variant.sku === detail.sku)?.sku ?? detail.sku
  const reference = detail.stats?.reference_price_cents ?? detail.reference_price_cents
  const liveAsk = bestAsk ?? reference

  const handleToggleWatch = (targetSku: string, next: boolean) => {
    if (toggleWatch.isPending) {
      return
    }
    toggleWatch.mutate(
      { sku: targetSku, watched: next },
      {
        onSuccess: (data) =>
          toast.success(
            data.toggle?.watched ?? next ? 'Added to your watchlist.' : 'Removed from your watchlist.',
            'Watchlist',
          ),
        onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
      },
    )
  }

  const addToBasket = () => {
    basket.addItem(
      {
        sku: detail.sku,
        name: detail.name,
        image: detail.image,
        rarityColor: detail.rarity_color,
      },
      {
        kind: 'limit',
        side: 'buy',
        sku: detail.sku,
        price_cents: liveAsk,
        qty: 1,
      },
    )
    toast.success(
      `${detail.name} added as a limit buy @ ${formatUsd(liveAsk)}. Open the basket to preview and execute.`,
      'Added to basket',
    )
  }

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-[11px] text-text3">
        <Link to="/market" className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender">
          <ArrowLeft className="size-3.5" aria-hidden /> Market
        </Link>
        <ChevronRight className="size-3" aria-hidden />
        <Link
          to={`/market?category=${encodeURIComponent(detail.category)}`}
          className="transition-colors hover:text-lavender"
        >
          {detail.category_name}
        </Link>
        {detail.collection_name && (
          <>
            <ChevronRight className="size-3" aria-hidden />
            <span>{detail.collection_name}</span>
          </>
        )}
        <ChevronRight className="size-3" aria-hidden />
        <span className="max-w-[260px] truncate text-text2">{detail.name}</span>
      </nav>

      <MarketPulseBar />

      <section
        className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card"
        style={{
          background: `radial-gradient(70% 110% at 8% 0%, ${detail.rarity_color}1c 0%, transparent 55%), #282633`,
        }}
      >
        <div className="relative grid gap-4 p-4 md:grid-cols-[minmax(220px,300px)_minmax(0,1fr)] md:p-5">
          <div
            className="relative flex aspect-square items-center justify-center overflow-hidden rounded-card border border-line"
            style={{
              background: `radial-gradient(90% 90% at 50% 35%, ${detail.rarity_color}26 0%, #100f14 72%)`,
            }}
          >
            <ItemImage
              image={detail.image}
              alt={detail.name}
              className="size-full p-6"
              glowColor={detail.rarity_color}
              eager
            />
            {detail.discount_vs_reference_bps != null && detail.discount_vs_reference_bps > 0 && (
              <span className="num absolute top-3 left-3 rounded-md bg-mint px-2 py-1 text-xs font-extrabold text-[#06170e] shadow-sm">
                {formatDiscountBps(detail.discount_vs_reference_bps)} vs Steam
              </span>
            )}
            <div className="absolute inset-x-3 bottom-3 flex items-end justify-between gap-2">
              <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
              {detail.sparkline.length > 1 && (
                <span className="w-20 rounded-md border border-line bg-black/45 px-1 py-0.5 backdrop-blur">
                  <Sparkline
                    data={detail.sparkline}
                    positive={(detail.change_24h_bps ?? 0) >= 0}
                    width={72}
                    height={22}
                  />
                </span>
              )}
            </div>
            <RarityBar color={detail.rarity_color} className="absolute inset-x-0 bottom-0" />
          </div>

          <div className="flex min-w-0 flex-col">
            <div className="flex flex-wrap items-center gap-2">
              <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
              <Badge tone="neutral">{detail.category_name}</Badge>
              {detail.provenance_eligible && <Badge tone="lavender">Pedigree eligible</Badge>}
              {detail.demand && (
                <Badge
                  tone={
                    detail.demand.label === 'heating'
                      ? 'profit'
                      : detail.demand.label === 'cooling'
                        ? 'loss'
                        : 'info'
                  }
                >
                  <Sparkles className="size-3" aria-hidden /> Demand {detail.demand.label}
                </Badge>
              )}
            </div>

            <h1 className="mt-2 text-[22px] leading-tight font-bold tracking-tight text-white md:text-[28px]">
              {detail.name}
            </h1>
            {variantLine && <p className="mt-1 text-xs text-text2">{variantLine}</p>}

            <div className="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-5">
              <DetailStat label={bestAsk != null ? 'Best ask' : 'Reference · no asks'}>
                <PriceFlash valueCents={liveAsk} className="text-lg font-bold text-white">
                  {formatUsd(liveAsk)}
                </PriceFlash>
              </DetailStat>
              <DetailStat label="Steam ref (simulated)">
                <span className="text-text2 line-through decoration-text3/60">
                  {formatUsd(reference)}
                </span>
              </DetailStat>
              <DetailStat label="FVM">
                <PriceFlash valueCents={detail.fvm_cents} className="text-lavender-dim">
                  {formatUsd(detail.fvm_cents)}
                </PriceFlash>
              </DetailStat>
              <DetailStat label="24h change">
                <ChangeBadge bps={detail.change_24h_bps} />
              </DetailStat>
              {detail.discount_vs_reference_bps != null && bestAsk != null && (
                <DetailStat label="vs Steam">
                  <span
                    className={cn(
                      detail.discount_vs_reference_bps >= 0 ? 'text-mint' : 'text-warn',
                    )}
                  >
                    {formatPercentBps(detail.discount_vs_reference_bps, { signed: true })}
                  </span>
                </DetailStat>
              )}
            </div>

            {detail.description && (
              <p className="mt-3 max-w-3xl text-xs leading-relaxed text-text2">{detail.description}</p>
            )}

            <div className="mt-4 flex flex-wrap items-center gap-2">
              <Button
                variant="primary"
                size="md"
                onClick={addToBasket}
                leftIcon={<ShoppingBasket className="size-4" />}
              >
                Add to basket
              </Button>
              <Button
                variant="secondary"
                size="md"
                onClick={() => setOrdersOpen(true)}
                leftIcon={<ListOrdered className="size-4" />}
              >
                My orders
              </Button>
              <WatchlistButton
                sku={detail.sku}
                watched={watched}
                pending={toggleWatch.isPending}
                onToggle={handleToggleWatch}
                withLabel
                size="md"
              />
              <PriceAlertControl sku={detail.sku} />
              <Link
                to={`/tape?sku=${encodeURIComponent(detail.sku)}`}
                className={buttonClasses('ghost', 'md')}
              >
                <History className="size-4" aria-hidden /> View tape / replay
              </Link>
            </div>

            <div className="mt-4 border-t border-line pt-3">
              <MarketBadges item={detail} />
            </div>
          </div>
        </div>

        {detail.variants.length > 1 && (
          <div className="relative border-t border-line bg-canvas/35 px-4 py-3 md:px-5">
            <div className="mb-1.5 flex items-center justify-between">
              <span className="micro-label text-text3">
                Variants · {detail.variants.length} sibling SKUs
              </span>
              <span className="text-[10px] text-text3">Switch without losing your place</span>
            </div>
            <div className="flex gap-1.5 overflow-x-auto pb-1 scrollbar-none">
              {detail.variants.map((variant) => {
                const active = variant.sku === currentVariantSku
                const label = [variant.wear, variant.edition && variant.edition !== 'normal' ? variant.edition : null]
                  .filter(Boolean)
                  .join(' · ')
                const price = variant.best_ask_cents ?? variant.reference_price_cents
                return (
                  <Link
                    key={variant.sku}
                    to={`/market/${encodeURIComponent(variant.sku)}`}
                    aria-current={active ? 'page' : undefined}
                    className={cn(
                      'flex shrink-0 items-center gap-2 rounded-control border px-2.5 py-1.5 text-[11px] transition-colors',
                      active
                        ? 'border-purple/55 bg-purple/15 text-lavender'
                        : 'border-line bg-surface/60 text-text2 hover:border-line-strong hover:text-text',
                    )}
                    title={variant.name}
                  >
                    <span className="font-medium capitalize">
                      {label || 'Variant'}
                    </span>
                    {variant.best_ask_cents == null && (
                      <span className="text-[9px] text-text3">no ask</span>
                    )}
                    <span className="num text-text">{formatUsd(price)}</span>
                  </Link>
                )
              })}
            </div>
          </div>
        )}
      </section>

      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_360px]">
        <div className="min-w-0 space-y-4">
          <PriceStatsPanel item={detail} />

          {(detail.demand != null || detail.consensus != null) && (
            <div className="grid gap-4 md:grid-cols-2">
              {detail.demand != null && <DemandWidget demand={detail.demand} />}
              {detail.consensus != null && <ConsensusWidget consensus={detail.consensus} />}
            </div>
          )}

          <MarketChartPanel sku={detail.sku} referencePriceCents={reference} />

          <OrderBookPanel sku={detail.sku} />

          <RecentTradesPanel sku={detail.sku} trades={detail.recent_trades} />
        </div>

        <div className="min-w-0 lg:sticky lg:top-[112px]">
          <OrderTicket
            key={detail.sku}
            initialMode={initialTicketMode}
            initialSide={initialTicketSide}
            item={detail}
            bestBidCents={bestBid}
            bestAskCents={bestAsk}
            lastCents={detail.last_price_cents}
          />
        </div>
      </div>

      <MyOrdersDrawer open={ordersOpen} onClose={() => setOrdersOpen(false)} />
    </div>
  )
}

function DetailStat({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-sm font-semibold">{children}</p>
    </div>
  )
}
