import { Link, useParams, useSearchParams } from 'react-router-dom'
import {
  ArrowLeft,
  ArrowLeftRight,
  Crosshair,
  ChevronRight,
  History,
  ListOrdered,
  ShoppingBasket,
  Sparkles,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import {
  useMarketDetail,
  useMarketItems,
  useToggleWatchlist,
  useWatchlist,
} from '../../hooks/queries'
import { useBasket } from '../../context/basket'
import { floatView } from '../../lib/floatView'
import { itemDisplayName } from '../../lib/skuDisplay'
import { stickerSlotsAllowed } from '../../lib/stickerSlots'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import {
  formatDiscountBps,
  formatFloatMicro,
  formatPercentBps,
  formatQty,
  formatUsd,
} from '../../lib/format'
import { marketBestAskQty, marketBestAskQtyLabel, marketBestBidQty } from '../../lib/availability'
import { Badge, RarityPill } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { buttonClasses } from '../../components/ui/buttonClasses'
import { FloatBadges } from '../../components/ui/FloatBadges'
import { Panel } from '../../components/ui/Card'
import { ItemImage } from '../../components/ui/ItemImage'
import { RarityBar } from '../../components/ui/RarityBar'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { PageShell } from '../../components/layout/PageShell'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Sparkline } from '../../components/ui/Sparkline'
import { Tabs } from '../../components/ui/Tabs'
import { useToast } from '../../components/ui/ToastContext'
import { ChangeBadge } from '../../components/ui/Usd'
import { MarketCard } from '../../components/market/MarketCard'
import { MarketChartPanel } from '../../components/market/MarketChartPanel'
import {
  ConsensusWidget,
  DemandWidget,
  MarketBadges,
  PriceStatsPanel,
} from '../../components/market/MarketWidgets'
import { MyOrdersDrawer } from '../../components/market/MyOrdersDrawer'
import { IndicativeBookPanel } from '../../components/market/IndicativeBookPanel'
import { MarketDepthPanel, type DepthSelection } from '../../components/market/MarketDepthPanel'
import { RfqPanel } from '../../components/market/RfqPanel'
import { SorPreviewPanel } from '../../components/market/SorPreviewPanel'
import { DEFAULT_MARKET_ORDER_PROFILE } from '../../lib/marketProfile'
import { OrderBookPanel } from '../../components/market/OrderBookPanel'
import { RecentTradesPanel } from '../../components/market/RecentTradesPanel'
import { PriceAlertControl } from '../../components/market/PriceAlertControl'
import { PriceFlash } from '../../components/ui/PriceFlash'
import { WatchlistButton } from '../../components/market/WatchlistButton'
import { AutoBuyRulesDrawer } from '../../components/market/AutoBuyRulesDrawer'
import { OrderTicket, type TicketMode } from '../../components/market/ticket/OrderTicket'
import { useRef, useState, type ReactNode } from 'react'

type DetailTab = 'ticket' | 'book' | 'trades' | 'stats'

export function MarketDetailPage() {
  const { sku } = useParams<{ sku: string }>()
  const [searchParams] = useSearchParams()
  const detailQuery = useMarketDetail(sku)
  const watchlist = useWatchlist(true)
  const toggleWatch = useToggleWatchlist()
  const basket = useBasket()
  const toast = useToast()
  const [ordersOpen, setOrdersOpen] = useState(false)
  const [autoBuyOpen, setAutoBuyOpen] = useState(false)
  const [tab, setTab] = useState<DetailTab>('ticket')
  const [ticketPrefill, setTicketPrefill] = useState<(DepthSelection & { nonce: number }) | null>(
    null,
  )
  const advancedSectionRef = useRef<HTMLElement | null>(null)

  const openOrderTicket = () => {
    setTab('ticket')
    window.requestAnimationFrame(() => {
      const reduced =
        typeof window !== 'undefined' &&
        window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
      advancedSectionRef.current?.scrollIntoView?.({
        behavior: reduced ? 'auto' : 'smooth',
        block: 'start',
      })
    })
  }

  const handleDepthSelect = (selection: DepthSelection) => {
    setTicketPrefill((previous) => ({
      ...selection,
      nonce: (previous?.nonce ?? 0) + 1,
    }))
    openOrderTicket()
  }

  const ticketParam = searchParams.get('ticket')
  const initialTicketMode: TicketMode | undefined =
    ticketParam === 'limit' ||
    ticketParam === 'market' ||
    ticketParam === 'ladder' ||
    ticketParam === 'iceberg' ||
    ticketParam === 'advanced'
      ? ticketParam
      : undefined
  const sideParam = searchParams.get('side')
  const initialTicketSide = sideParam === 'sell' ? 'sell' : sideParam === 'buy' ? 'buy' : undefined
  const detail = detailQuery.data
  const watched = (watchlist.data?.items ?? []).includes(sku ?? '')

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

  if (detailQuery.isError || !detail) {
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

  const displayName = itemDisplayName({ name: detail.name, base_name: detail.base_name, sku: detail.sku })
  const bestAsk = detail.best_ask_cents
  const bestBid = detail.best_bid_cents
  const askQty = marketBestAskQty(detail)
  const askQtyLabel = marketBestAskQtyLabel(detail)
  const bidQty = marketBestBidQty(detail)
  const variantLine = [detail.wear_name, editionLabel(detail.edition)].filter(Boolean).join(' · ')
  const currentVariantSku = detail.variants.find((variant) => variant.sku === detail.sku)?.sku ?? detail.sku
  const reference = detail.stats?.reference_price_cents ?? detail.reference_price_cents
  const liveAsk = bestAsk ?? reference
  const previewWear = detail.preview_wear ?? detail.wear
  const previewEdition = detail.preview_edition ?? detail.edition
  const floats = floatView({
    floatless: detail.floatless,
    preview_float_micro: detail.preview_float_micro,
    preview_float_percentile_bps: detail.preview_float_percentile_bps,
    preview_float_tier: detail.preview_float_tier,
    preview_float_badges: detail.preview_float_badges,
  })
  const previewStickers = detail.preview_stickers ?? []
  const stickerSlots = stickerSlotsAllowed(detail)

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
        name: displayName,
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
      `${displayName} added as a limit buy @ ${formatUsd(liveAsk)}. Open the basket to preview and execute.`,
      'Added to basket',
    )
  }

  return (
    <PageShell width="wide">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-micro text-text3">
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
        <span className="max-w-[260px] truncate text-text2">{displayName}</span>
      </nav>

      <section
        className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card"
        style={{
          background: `radial-gradient(70% 110% at 8% 0%, ${detail.rarity_color}1c 0%, transparent 55%), var(--color-surface)`,
        }}
      >
        <div className="relative grid gap-5 p-4 md:grid-cols-[minmax(300px,420px)_minmax(0,1fr)] md:p-6">
          <div
            className="relative flex aspect-square items-center justify-center overflow-hidden rounded-card border border-line"
            style={{
              background: `radial-gradient(90% 90% at 50% 35%, ${detail.rarity_color}26 0%, var(--color-canvas) 72%)`,
            }}
          >
            <ItemImage
              image={detail.image}
              alt={displayName}
              className="size-full p-6"
              glowColor={detail.rarity_color}
              eager
            />
            {detail.discount_vs_reference_bps != null && detail.discount_vs_reference_bps > 0 && (
              <span className="num absolute top-3 left-3 rounded-md bg-mint px-2 py-1 text-xs font-extrabold text-on-mint shadow-sm">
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
              {detail.collection_name && <Badge tone="outline">{detail.collection_name}</Badge>}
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

            <h1 className="mt-2 text-[24px] leading-tight font-bold tracking-tight text-white md:text-[32px]">
              {displayName}
            </h1>
            {variantLine && <p className="mt-1 text-xs text-text2">{variantLine}</p>}

            <div className="mt-4 flex flex-wrap items-end gap-x-4 gap-y-2">
              <div>
                <p className="text-micro tracking-wide text-text3 uppercase">
                  {bestAsk != null ? 'Buy now · best ask' : 'Reference · no live ask'}
                </p>
                <p className="num text-[32px] leading-none font-extrabold tracking-tight text-white">
                  <PriceFlash valueCents={liveAsk}>{formatUsd(liveAsk)}</PriceFlash>
                </p>
                {askQtyLabel && (
                  <p
                    className="num mt-1.5 text-micro leading-tight font-semibold break-words text-mint"
                    title={`${askQtyLabel} — ${displayName}`}
                  >
                    {askQtyLabel}
                  </p>
                )}
              </div>
              <div className="pb-0.5">
                <p className="text-micro tracking-wide text-text3 uppercase">Steam reference</p>
                <p className="num text-sm text-text2 line-through decoration-text3/60">
                  {formatUsd(reference)}
                </p>
              </div>
              {detail.discount_vs_reference_bps != null && (
                <span
                  className={cn(
                    'num mb-0.5 rounded-md px-2 py-1 text-xs font-bold',
                    detail.discount_vs_reference_bps > 0
                      ? 'bg-mint/15 text-mint'
                      : 'bg-warn/15 text-warn',
                  )}
                >
                  {detail.discount_vs_reference_bps > 0 ? 'Below Steam' : 'Over Steam'}{' '}
                  {formatPercentBps(Math.abs(detail.discount_vs_reference_bps), { signed: false })}
                </span>
              )}
              <span className="mb-0.5">
                <ChangeBadge bps={detail.change_24h_bps} />
              </span>
            </div>

            <div className="mt-4 flex flex-wrap items-center gap-2">
              <Button
                variant="primary"
                size="md"
                onClick={addToBasket}
                leftIcon={<ShoppingBasket className="size-4" />}
              >
                Add to basket
              </Button>
              <Link
                to={`/trade?search=${encodeURIComponent(detail.base_name)}`}
                className={buttonClasses('secondary', 'md')}
              >
                <ArrowLeftRight className="size-4" aria-hidden /> Trade
              </Link>
              <WatchlistButton
                sku={detail.sku}
                displayName={displayName}
                watched={watched}
                pending={toggleWatch.isPending}
                onToggle={handleToggleWatch}
                withLabel
                size="md"
              />
              <PriceAlertControl sku={detail.sku} displayName={displayName} />
              <Button
                variant="secondary"
                size="md"
                onClick={() => setAutoBuyOpen(true)}
                leftIcon={<Crosshair className="size-4" aria-hidden />}
                aria-label={`Auto-Buy (Sniper) rules for ${displayName}`}
              >
                Auto-Buy
              </Button>
              <Link
                to={`/tape?sku=${encodeURIComponent(detail.sku)}`}
                className={buttonClasses('ghost', 'md')}
              >
                <History className="size-4" aria-hidden /> View tape
              </Link>
            </div>

            <div className="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-4">
              <DetailStat label="Wear">
                <span className="text-text">
                  {previewWear ? wearLabel(previewWear) ?? previewWear : '—'}
                </span>
              </DetailStat>
              <DetailStat label="Edition">
                <span className="text-text">
                  {previewEdition ? editionLabel(previewEdition) ?? previewEdition : '—'}
                </span>
              </DetailStat>
              <DetailStat label="Float">
                <span className="text-text">
                  {floats.floatless
                    ? 'Floatless'
                    : floats.float_micro != null
                      ? formatFloatMicro(floats.float_micro)
                      : 'Range'}
                </span>
              </DetailStat>
              <DetailStat label="Stickers">
                <span className="text-text">
                  {stickerSlots > 0 ? `${previewStickers.length}/${stickerSlots}` : '—'}
                </span>
              </DetailStat>
            </div>

            <FloatBadges
              badges={floats.float_badges}
              tier={floats.float_tier}
              testId="market-detail-float-badges"
              className="mt-2"
            />

            {previewStickers.length > 0 && (
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                {previewStickers.map((sticker) => (
                  <span
                    key={`${sticker.slot}:${sticker.sticker_sku}`}
                    title={itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                    className="inline-flex items-center gap-1.5 rounded-md border border-line bg-canvas/60 px-1.5 py-0.5 text-micro text-text2"
                  >
                    {sticker.image ? (
                      <img
                        src={`/images/${encodeURIComponent(sticker.image)}`}
                        alt=""
                        loading="lazy"
                        className="size-4 object-contain"
                      />
                    ) : null}
                    <span className="max-w-[160px] truncate">
                      {itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                    </span>
                  </span>
                ))}
              </div>
            )}

            {detail.description && (
              <p className="mt-3 max-w-3xl text-xs leading-relaxed text-text2">{detail.description}</p>
            )}

            <div className="mt-3 border-t border-line pt-3">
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
              <span className="text-micro text-text3">Switch wear/edition without losing your place</span>
            </div>
            <div className="flex gap-1.5 overflow-x-auto pb-1 scrollbar-none">
              {detail.variants.map((variant) => {
                const active = variant.sku === currentVariantSku
                const label = [
                  wearLabel(variant.wear),
                  variant.edition && variant.edition !== 'normal'
                    ? editionLabel(variant.edition)
                    : null,
                ]
                  .filter(Boolean)
                  .join(' · ')
                const price = variant.best_ask_cents ?? variant.reference_price_cents
                return (
                  <Link
                    key={variant.sku}
                    to={`/market/${encodeURIComponent(variant.sku)}`}
                    aria-current={active ? 'page' : undefined}
                    className={cn(
                      'flex shrink-0 items-center gap-2 rounded-full border px-2.5 py-1.5 text-micro transition-colors',
                      active
                        ? 'border-purple/55 bg-purple/15 text-lavender'
                        : 'border-line bg-surface/60 text-text2 hover:border-line-strong hover:text-text',
                    )}
                    title={itemDisplayName({ name: variant.name, sku: variant.sku })}
                  >
                    <span className="font-medium">{label || 'Variant'}</span>
                    {variant.best_ask_cents == null && (
                      <span className="text-micro text-text3">no ask</span>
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
          <MarketChartPanel sku={detail.sku} referencePriceCents={reference} />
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
          <Panel
            title="Order summary"
            subtitle="Instant buy or manage resting orders"
            tone="brand"
            bodyClassName="space-y-3 p-3.5"
          >
            <div className="grid grid-cols-2 gap-2">
              <DetailStat label="Best ask">
                {bestAsk != null ? (
                  <>
                    <PriceFlash valueCents={bestAsk}>{formatUsd(bestAsk)}</PriceFlash>
                    {askQty != null && (
                      <span className="block text-micro font-normal text-text3">
                        {formatQty(askQty)} available
                        {detail.best_ask_source ? ` · ${detail.best_ask_source}` : ''}
                      </span>
                    )}
                    {(detail.ask_depth_units ?? 0) > 0 && (
                      <span className="num block text-micro font-normal text-text3">
                        Depth {formatQty(detail.ask_depth_units ?? 0)} · {detail.ask_level_count ?? 0} levels
                      </span>
                    )}
                  </>
                ) : (
                  '—'
                )}
              </DetailStat>
              <DetailStat label="Best bid">
                {bestBid != null ? (
                  <>
                    {formatUsd(bestBid)}
                    {bidQty != null && (
                      <span className="block text-micro font-normal text-text3">
                        {formatQty(bidQty)} bid
                        {detail.best_bid_source ? ` · ${detail.best_bid_source}` : ''}
                      </span>
                    )}
                    {(detail.bid_depth_units ?? 0) > 0 && (
                      <span className="num block text-micro font-normal text-text3">
                        Depth {formatQty(detail.bid_depth_units ?? 0)} · {detail.bid_level_count ?? 0} levels
                      </span>
                    )}
                  </>
                ) : (
                  '—'
                )}
              </DetailStat>
              <DetailStat label="FVM">
                <PriceFlash valueCents={detail.fvm_cents}>
                  {formatUsd(detail.fvm_cents)}
                </PriceFlash>
              </DetailStat>
              <DetailStat label="Spread">
                {detail.spread_bps != null
                  ? formatPercentBps(detail.spread_bps, { signed: false, decimals: 1 })
                  : '—'}
              </DetailStat>
            </div>
            <Button
              variant="primary"
              size="md"
              fullWidth
              onClick={addToBasket}
              leftIcon={<ShoppingBasket className="size-4" />}
            >
              {bestAsk != null ? `Buy · ${formatUsd(bestAsk)}` : 'Add limit buy to basket'}
            </Button>
            <div className="flex gap-2">
              <Button
                variant="secondary"
                size="sm"
                fullWidth
                onClick={() => setOrdersOpen(true)}
                leftIcon={<ListOrdered className="size-3.5" />}
              >
                My orders
              </Button>
              <Button
                variant="secondary"
                size="sm"
                fullWidth
                onClick={openOrderTicket}
              >
                Order ticket
              </Button>
            </div>
            {detail.executable_book &&
            (detail.executable_book.executable ||
              detail.executable_book.bids.length > 0 ||
              detail.executable_book.asks.length > 0) ? (
              <MarketDepthPanel
                book={detail.executable_book}
                onSelectOffer={handleDepthSelect}
              />
            ) : detail.indicative_book ? (
              <IndicativeBookPanel book={detail.indicative_book} />
            ) : null}
          </Panel>
        </div>
      </div>

      <section
        ref={advancedSectionRef}
        id="market-advanced"
        aria-label="Advanced market data"
        className="scroll-mt-24 rounded-panel border border-line bg-surface/70 p-3 shadow-card md:p-4"
      >
        <Tabs
          ariaLabel="Advanced order book and ticket"
          variant="pills"
          value={tab}
          onChange={(value) => setTab(value as DetailTab)}
          items={[
            { id: 'ticket', label: 'Order ticket' },
            { id: 'book', label: 'Order book' },
            { id: 'trades', label: 'Recent trades' },
            { id: 'stats', label: 'Stats & demand' },
          ]}
        />
        <div className="mt-3 min-w-0" role="tabpanel">
          {tab === 'ticket' && (
            <div className="max-w-xl">
              <OrderTicket
                key={`${detail.sku}:${ticketPrefill?.nonce ?? 0}`}
                initialMode={initialTicketMode}
                initialSide={initialTicketSide}
                item={detail}
                bestBidCents={bestBid}
                bestAskCents={bestAsk}
                lastCents={detail.last_price_cents}
                worldTimeMs={detail.world_time_ms}
                prefill={ticketPrefill}
              />
            </div>
          )}
          {tab === 'book' && (
            <OrderBookPanel sku={detail.sku} onSelectOffer={handleDepthSelect} />
          )}
          {tab === 'trades' && (
            <RecentTradesPanel sku={detail.sku} trades={detail.recent_trades} />
          )}
          {tab === 'stats' && (
            <div className="space-y-4">
              <PriceStatsPanel item={detail} />
              {(detail.demand != null || detail.consensus != null) && (
                <div className="grid gap-4 md:grid-cols-2">
                  {detail.demand != null && <DemandWidget demand={detail.demand} />}
                  {detail.consensus != null && <ConsensusWidget consensus={detail.consensus} />}
                </div>
              )}
            </div>
          )}
        </div>
      </section>

      <MyOrdersDrawer open={ordersOpen} onClose={() => setOrdersOpen(false)} />
      <AutoBuyRulesDrawer
        open={autoBuyOpen}
        onClose={() => setAutoBuyOpen(false)}
        presetSku={detail.sku}
        presetName={displayName}
      />
    </PageShell>
  )
}

function SimilarItems({
  detail,
  watchedSet,
  watchPending,
  onToggleWatch,
}: {
  detail: NonNullable<ReturnType<typeof useMarketDetail>['data']>
  watchedSet: Set<string>
  watchPending?: string
  onToggleWatch: (sku: string, next: boolean) => void
}) {
  const query = useMarketItems(
    {
      category: detail.category,
      collection: detail.collection ?? undefined,
      per_page: 9,
      sort: 'biggest_discount',
    },
    true,
  )
  const items = (query.data?.items ?? []).filter((item) => item.sku !== detail.sku).slice(0, 6)
  if (items.length === 0) {
    return null
  }
  return (
    <section aria-label="Similar items" className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-[18px] font-bold tracking-tight text-white">Similar items</h2>
        <Link
          to={`/market?category=${encodeURIComponent(detail.category)}`}
          className="text-micro font-semibold text-lavender hover:underline"
        >
          View all
        </Link>
      </div>
      <div className="flex gap-2.5 overflow-x-auto pb-2 scrollbar-none">
        {items.map((item) => (
          <div key={item.sku} className="w-[168px] shrink-0 sm:w-[176px]">
            <MarketCard
              item={item}
              watched={watchedSet.has(item.sku)}
              watchPending={watchPending === item.sku}
              onToggleWatch={onToggleWatch}
            />
          </div>
        ))}
      </div>
    </section>
  )
}

function DetailStat({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-sm font-semibold">{children}</p>
    </div>
  )
}
