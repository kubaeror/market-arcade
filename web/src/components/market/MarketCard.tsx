import { memo } from 'react'
import { Link } from 'react-router-dom'
import { Plus, ShieldCheck, ShoppingBasket } from 'lucide-react'

import type { MarketItemSummary } from '../../api/types'
import { useBasket } from '../../context/basket'
import { cn } from '../../lib/cn'
import {
  formatDiscountBps,
  formatPercentBps,
  formatQty,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { editionLabel } from '../../lib/catalogFacets'
import { Badge, RarityPill } from '../ui/Badge'
import { buttonClasses } from '../ui/buttonClasses'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import { Sparkline } from '../ui/Sparkline'
import { ChangeBadge } from '../ui/Usd'
import { IconButton } from '../ui/IconButton'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { WatchlistButton } from './WatchlistButton'

export interface MarketCardProps {
  item: MarketItemSummary
  watched: boolean
  watchPending?: boolean
  onToggleWatch: (sku: string, next: boolean) => void
}

function priceLabel(item: MarketItemSummary): { primary: number; isAsk: boolean } {
  if (item.best_ask_cents != null) {
    return { primary: item.best_ask_cents, isAsk: true }
  }
  return { primary: item.reference_price_cents, isAsk: false }
}

function shortWear(wear: string | null): string | null {
  return wear ? wear.toUpperCase() : null
}

export const MarketCard = memo(function MarketCard({
  item,
  watched,
  watchPending,
  onToggleWatch,
}: MarketCardProps) {
  const basket = useBasket()
  const toast = useToast()
  const price = priceLabel(item)
  const wearEdition = [shortWear(item.wear), editionLabel(item.edition)].filter(Boolean).join(' · ')
  const detailPath = `/market/${encodeURIComponent(item.sku)}`
  const discountBps = item.discount_vs_reference_bps

  const addToBasket = () => {
    const limitPrice = item.best_ask_cents ?? item.reference_price_cents
    basket.addItem(
      { sku: item.sku, name: item.name, image: item.image, rarityColor: item.rarity_color },
      { kind: 'limit', side: 'buy', sku: item.sku, price_cents: limitPrice, qty: 1 },
    )
    toast.success(`${item.name} added as a limit buy @ ${formatUsd(limitPrice)}.`, 'Added to basket')
  }

  return (
    <article
      className="group relative flex flex-col overflow-hidden rounded-[12px] border border-line bg-surface transition-all duration-200 hover:-translate-y-0.5 hover:border-purple/45 hover:shadow-pop"
      data-testid="market-card"
      data-sku={item.sku}
    >
      <div
        className="relative aspect-[4/3] overflow-hidden border-b border-line/70"
        style={{
          background: `radial-gradient(115% 100% at 50% 0%, ${item.rarity_color}26 0%, #211f2a 72%)`,
        }}
      >
        <Link to={detailPath} className="absolute inset-0 z-10" aria-label={`View ${item.name}`} />
        <div className="absolute inset-0 p-3 pt-7 pb-8">
          <ItemImage
            image={item.image}
            alt={item.name}
            className="size-full"
            glowColor={item.rarity_color}
          />
        </div>

        <div className="pointer-events-none absolute top-2 left-2 z-20 flex flex-col items-start gap-1">
          {item.best_ask_cents == null ? (
            <span className="rounded-md border border-line-strong bg-canvas/70 px-1.5 py-0.5 text-[10px] font-semibold text-text3 backdrop-blur">
              No asks
            </span>
          ) : discountBps != null && discountBps > 0 ? (
            <span className="num rounded-md bg-mint px-1.5 py-0.5 text-[11px] leading-none font-extrabold text-[#06170e] shadow-sm">
              {formatDiscountBps(discountBps)}
            </span>
          ) : discountBps != null && discountBps < 0 ? (
            <span className="num rounded-md border border-line-strong bg-canvas/70 px-1.5 py-0.5 text-[10px] font-semibold text-text2 backdrop-blur">
              +{formatPercentBps(Math.abs(discountBps), { signed: false, decimals: 1 })} over Steam
            </span>
          ) : null}
          {item.provenance_eligible && (
            <span className="inline-flex items-center gap-1 rounded-md border border-lavender-dim/30 bg-canvas/70 px-1.5 py-0.5 text-[9px] font-semibold text-lavender-dim backdrop-blur">
              <ShieldCheck className="size-2.5" aria-hidden /> Pedigree
            </span>
          )}
        </div>

        <div className="absolute top-2 right-2 z-20 flex items-center gap-1">
          <WatchlistButton
            sku={item.sku}
            watched={watched}
            pending={watchPending}
            onToggle={onToggleWatch}
          />
        </div>

        <div className="pointer-events-none absolute inset-x-2 bottom-2 z-20 flex items-end justify-between gap-2">
          <span className="num max-w-[64%] truncate rounded-md border border-line bg-canvas/70 px-1.5 py-0.5 text-[10px] font-medium text-text2 backdrop-blur">
            {item.stackable ? 'Stackable' : wearEdition || humanizeKey(item.kind)}
          </span>
          {item.sparkline.length > 1 && (
            <span className="w-[74px] shrink-0 rounded-md border border-line bg-canvas/60 px-1 py-0.5 backdrop-blur">
              <Sparkline
                data={item.sparkline}
                positive={(item.change_24h_bps ?? 0) >= 0}
                height={20}
                width={68}
                strokeWidth={1.4}
                ariaLabel={`${item.name} recent trend`}
              />
            </span>
          )}
        </div>
        <RarityBar color={item.rarity_color} className="absolute inset-x-0 bottom-0 z-20" />
      </div>

      <div className="flex min-h-0 flex-1 flex-col px-2.5 pt-2 pb-2.5">
        <div className="flex items-start justify-between gap-1.5">
          <Link
            to={detailPath}
            className="line-clamp-2 min-w-0 text-[12.5px] leading-snug font-semibold text-text transition-colors hover:text-lavender"
            title={item.name}
          >
            {item.name}
          </Link>
          <ChangeBadge bps={item.change_24h_bps} compact className="mt-0.5 shrink-0 text-[10px]" />
        </div>

        <div className="mt-1 flex items-center justify-between gap-2 text-[10.5px]">
          <span className="num truncate text-text3">
            {[shortWear(item.wear), editionLabel(item.edition), item.category_name]
              .filter(Boolean)
              .join(' · ')}
          </span>
          <RarityPill
            label={item.rarity_name}
            color={item.rarity_color}
            className="shrink-0 px-1.5 py-0 text-[9.5px]"
          />
        </div>

        <div className="mt-2.5 flex items-end justify-between gap-2">
          <div className="min-w-0">
            <p className="num text-[17px] leading-none font-bold tracking-tight text-white">
              {formatUsd(price.primary)}
            </p>
            <div className="mt-1 flex flex-wrap items-center gap-1.5">
              <span className="num text-[10px] text-text3 line-through decoration-text3/60">
                {formatUsd(item.reference_price_cents)}
              </span>
              {discountBps != null && discountBps > 0 && (
                <span className="num text-[10px] font-semibold text-mint">
                  -{formatPercentBps(discountBps, { signed: false, decimals: 1 })} vs Steam
                </span>
              )}
              {!price.isAsk && (
                <span className="text-[10px] text-text3">Reference · no asks</span>
              )}
            </div>
          </div>
          <div className="shrink-0 text-right text-[10px] text-text3">
            <p className="num">
              Vol <span className="text-text2">{formatQty(item.volume_24h_qty)}</span>
            </p>
            <p className="num mt-0.5">
              FVM <span className="text-text2">{formatUsd(item.fvm_cents)}</span>
            </p>
          </div>
        </div>

        <div className="mt-2 flex items-center justify-between gap-1.5 rounded-lg border border-line/70 bg-canvas/45 px-2 py-1 text-[10px] text-text3">
          <span className="num truncate">
            Bid{' '}
            <span className={item.best_bid_cents != null ? 'text-profit' : 'text-text3'}>
              {item.best_bid_cents != null ? formatUsd(item.best_bid_cents) : '—'}
            </span>
          </span>
          <span className="num truncate">
            Spread{' '}
            <span className="text-text2">
              {item.spread_bps != null
                ? formatPercentBps(item.spread_bps, { signed: false, decimals: 1 })
                : '—'}
            </span>
          </span>
          <span className="num truncate">
            Ask{' '}
            <span className={item.best_ask_cents != null ? 'text-loss' : 'text-text3'}>
              {item.best_ask_cents != null ? formatUsd(item.best_ask_cents) : '—'}
            </span>
          </span>
        </div>

        <div className="mt-2 flex items-center gap-1.5">
          <Link
            to={`${detailPath}?intent=buy`}
            className={cn(buttonClasses('primary', 'sm'), 'h-9 min-w-0 flex-1 text-[12px]')}
          >
            {item.best_ask_cents != null ? `Buy · ${formatUsd(item.best_ask_cents)}` : 'Place bid'}
            <span className="sr-only"> {item.name}</span>
          </Link>
          <Tooltip content="Add limit buy to basket">
            <IconButton
              label={`Add ${item.name} to basket`}
              tone="default"
              className="size-9 border border-line bg-raised/70"
              onClick={addToBasket}
            >
              <ShoppingBasket className="size-4" aria-hidden />
            </IconButton>
          </Tooltip>
          <Link
            to={detailPath}
            className="inline-flex size-9 items-center justify-center rounded-control border border-line bg-raised/70 text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
            aria-label={`Open details and chart for ${item.name}`}
            title="Details, book & chart"
          >
            <Plus className="size-4" aria-hidden />
          </Link>
        </div>
      </div>
    </article>
  )
})

export const MarketListRow = memo(function MarketListRow({
  item,
  watched,
  watchPending,
  onToggleWatch,
}: MarketCardProps) {
  const price = priceLabel(item)
  const variantLine = [shortWear(item.wear), editionLabel(item.edition), item.category_name]
    .filter(Boolean)
    .join(' · ')
  const detailPath = `/market/${encodeURIComponent(item.sku)}`
  return (
    <article
      className="flex flex-col gap-3 rounded-card border border-line bg-surface p-3 transition-colors hover:border-purple/45 sm:flex-row sm:items-center"
      data-testid="market-list-row"
      data-sku={item.sku}
    >
      <Link
        to={detailPath}
        className="relative flex h-24 w-full shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line sm:w-36"
        style={{
          background: `radial-gradient(100% 100% at 50% 0%, ${item.rarity_color}26, #211f2a 72%)`,
        }}
      >
        <ItemImage
          image={item.image}
          alt={item.name}
          className="size-full p-2"
          glowColor={item.rarity_color}
        />
        <RarityBar color={item.rarity_color} className="absolute bottom-0" />
      </Link>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <Link
            to={detailPath}
            className="text-sm font-semibold text-text hover:text-lavender"
          >
            {item.name}
          </Link>
          <RarityPill label={item.rarity_name} color={item.rarity_color} />
          {item.provenance_eligible && <Badge tone="lavender">Pedigree</Badge>}
          {item.demand && <Badge tone="neutral">{humanizeKey(item.demand.label)}</Badge>}
        </div>
        <p className="mt-0.5 text-xs text-text3">{variantLine}</p>
        <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-text3">
          <span className="num">
            Bid {item.best_bid_cents != null ? formatUsd(item.best_bid_cents) : '—'}
          </span>
          <span className="num">
            Ask {item.best_ask_cents != null ? formatUsd(item.best_ask_cents) : '—'}
          </span>
          <span className="num">
            Spread{' '}
            {item.spread_bps != null
              ? formatPercentBps(item.spread_bps, { signed: false, decimals: 1 })
              : '—'}
          </span>
          <span className="num">Vol {formatQty(item.volume_24h_qty)}</span>
          <ChangeBadge bps={item.change_24h_bps} compact />
        </div>
      </div>
      <div className="hidden w-24 shrink-0 md:block">
        <Sparkline
          data={item.sparkline}
          positive={(item.change_24h_bps ?? 0) >= 0}
          width={96}
          height={32}
        />
      </div>
      <div className="flex shrink-0 flex-col items-end gap-1 sm:min-w-36">
        <div className="flex items-center gap-1.5">
          <span className="num text-base font-bold text-white">{formatUsd(price.primary)}</span>
          {item.discount_vs_reference_bps != null && item.discount_vs_reference_bps > 0 && (
            <Badge tone="mint">{formatDiscountBps(item.discount_vs_reference_bps)}</Badge>
          )}
        </div>
        <span className="num text-[10px] text-text3">
          Steam ref {formatUsd(item.reference_price_cents)}
        </span>
        <div className="mt-1 flex items-center gap-1.5">
          <WatchlistButton
            sku={item.sku}
            watched={watched}
            pending={watchPending}
            onToggle={onToggleWatch}
          />
          <Link to={`${detailPath}?intent=buy`} className={buttonClasses('primary', 'sm')}>
            Buy
          </Link>
        </div>
      </div>
    </article>
  )
})
