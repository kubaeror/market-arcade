import { Link } from 'react-router-dom'
import { Plus, ShieldCheck, ShoppingBasket } from 'lucide-react'

import type { MarketItemSummary } from '../../api/types'
import { useBasket } from '../../context/BasketContext'
import { cn } from '../../lib/cn'
import {
  formatDiscountBps,
  formatPercentBps,
  formatQty,
  formatRateBps,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { editionLabel } from '../../lib/catalogFacets'
import { Badge, RarityPill } from '../ui/Badge'
import { buttonClasses } from '../ui/Button'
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

function priceLabel(item: MarketItemSummary): { primary: number; label: string; isAsk: boolean } {
  if (item.best_ask_cents != null) {
    return { primary: item.best_ask_cents, label: 'Best ask', isAsk: true }
  }
  return { primary: item.reference_price_cents, label: 'Reference · no asks', isAsk: false }
}

export function MarketCard({ item, watched, watchPending, onToggleWatch }: MarketCardProps) {
  const basket = useBasket()
  const toast = useToast()
  const price = priceLabel(item)
  const variantLine = [item.wear_name, editionLabel(item.edition)].filter(Boolean).join(' · ')
  const detailPath = `/market/${encodeURIComponent(item.sku)}`

  const addToBasket = () => {
    const limitPrice = item.best_ask_cents ?? item.reference_price_cents
    basket.addItem(
      { sku: item.sku, name: item.name, image: item.image, rarityColor: item.rarity_color },
      { kind: 'limit', side: 'buy', sku: item.sku, price_cents: limitPrice, qty: 1 },
    )
    toast.success(`${item.name} added as a limit buy @ ${formatUsd(limitPrice)}.`, 'Added to basket')
  }

  const discountClass =
    item.discount_vs_reference_bps != null && item.discount_vs_reference_bps > 0
      ? 'border-gold/40 bg-gold/18 text-gold'
      : 'border-line-strong bg-black/55 text-text2'

  return (
    <article
      className="group card-surface relative flex flex-col overflow-hidden p-2.5 transition-all duration-200 hover:-translate-y-0.5 hover:border-line-strong hover:shadow-pop"
      data-testid="market-card"
      data-sku={item.sku}
    >
      <div
        className="relative aspect-[4/3] overflow-hidden rounded-xl border border-line/80"
        style={{
          background: `radial-gradient(120% 100% at 50% 0%, ${item.rarity_color}22 0%, #0d1117 68%)`,
        }}
      >
        <Link
          to={detailPath}
          className="absolute inset-0 z-10"
          aria-label={`View ${item.name}`}
        />
        <div className="absolute inset-0 p-3 pt-5 pb-7">
          <ItemImage
            image={item.image}
            alt={item.name}
            className="size-full"
            glowColor={item.rarity_color}
          />
        </div>

        <div className="pointer-events-none absolute top-2 left-2 z-20 flex flex-col items-start gap-1">
          {item.best_ask_cents == null ? (
            <span className="rounded-md border border-line-strong bg-black/60 px-1.5 py-0.5 text-[10px] font-semibold text-text3 backdrop-blur">
              No asks
            </span>
          ) : item.discount_vs_reference_bps != null && item.discount_vs_reference_bps > 0 ? (
            <span className={cn('rounded-md border px-1.5 py-0.5 text-[11px] font-bold backdrop-blur', discountClass)}>
              {formatDiscountBps(item.discount_vs_reference_bps)}
            </span>
          ) : item.discount_vs_reference_bps != null && item.discount_vs_reference_bps < 0 ? (
            <span className={cn('rounded-md border px-1.5 py-0.5 text-[10px] font-semibold backdrop-blur', discountClass)}>
              +{formatRateBps(Math.abs(item.discount_vs_reference_bps), 1)} over Steam
            </span>
          ) : null}
          {item.provenance_eligible && (
            <span className="inline-flex items-center gap-1 rounded-md border border-cyan/30 bg-black/55 px-1.5 py-0.5 text-[9px] font-semibold text-cyan backdrop-blur">
              <ShieldCheck className="size-2.5" aria-hidden /> Pedigree
            </span>
          )}
          {item.demand && (
            <span
              className={cn(
                'rounded-md border px-1.5 py-0.5 text-[9px] font-semibold capitalize backdrop-blur',
                item.demand.label === 'heating'
                  ? 'border-profit/35 bg-black/55 text-profit'
                  : item.demand.label === 'cooling'
                    ? 'border-loss/30 bg-black/55 text-loss'
                    : 'border-line bg-black/55 text-text3',
              )}
            >
              {item.demand.label}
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
          <span className="max-w-[62%] truncate rounded-md border border-line bg-black/45 px-1.5 py-0.5 text-[10px] text-text2 backdrop-blur">
            {item.stackable ? 'Stackable' : variantLine || humanizeKey(item.kind)}
          </span>
          <div className="w-[84px] shrink-0 rounded-md border border-line bg-black/40 px-1 py-0.5 backdrop-blur">
            <Sparkline
              data={item.sparkline}
              positive={(item.change_24h_bps ?? 0) >= 0}
              height={22}
              width={78}
              strokeWidth={1.4}
              ariaLabel={`${item.name} recent trend`}
            />
          </div>
        </div>
      </div>

      <div className="mt-2.5 flex min-h-0 flex-1 flex-col px-0.5">
        <div className="flex items-start justify-between gap-2">
          <Link
            to={detailPath}
            className="line-clamp-2 min-w-0 font-display text-[13px] leading-snug font-semibold text-text transition-colors hover:text-cyan"
            title={item.name}
          >
            {item.name}
          </Link>
          <ChangeBadge bps={item.change_24h_bps} compact className="mt-0.5 shrink-0" />
        </div>

        <div className="mt-1 flex items-center justify-between gap-2">
          <span className="truncate text-[11px] text-text3">
            {[item.wear_name, editionLabel(item.edition), item.category_name].filter(Boolean).join(' · ')}
          </span>
          <RarityPill label={item.rarity_name} color={item.rarity_color} className="shrink-0 px-1.5 py-0 text-[10px]" />
        </div>

        <RarityBar color={item.rarity_color} className="mt-2" />

        <div className="mt-2.5 flex items-end justify-between gap-2">
          <div className="min-w-0">
            <p className="text-[10px] tracking-wide text-text3 uppercase">{price.label}</p>
            <p
              className={cn(
                'num text-[17px] leading-tight font-semibold tracking-tight',
                price.isAsk ? 'text-text' : 'text-text2',
              )}
            >
              {formatUsd(price.primary)}
            </p>
            <div className="mt-1 flex flex-wrap items-center gap-1.5">
              <span className="num text-[10px] text-text3">
                Steam ref <span className="text-text2">{formatUsd(item.reference_price_cents)}</span>
              </span>
              {item.discount_vs_reference_bps != null && item.discount_vs_reference_bps > 0 && (
                <span className="num rounded bg-cyan/10 px-1 py-px text-[10px] font-medium text-cyan">
                  {formatPercentBps(item.discount_vs_reference_bps, { signed: false, decimals: 1 })} below Steam
                </span>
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

        <div className="mt-2 flex items-center justify-between gap-1.5 rounded-lg border border-line/70 bg-bg/45 px-2 py-1.5 text-[10px] text-text3">
          <span className="num truncate">
            Bid{' '}
            <span className={item.best_bid_cents != null ? 'text-profit' : 'text-text3'}>
              {item.best_bid_cents != null ? formatUsd(item.best_bid_cents) : '—'}
            </span>
          </span>
          <span className="num truncate">
            Spread{' '}
            <span className="text-text2">
              {item.spread_bps != null ? formatPercentBps(item.spread_bps, { signed: false, decimals: 1 }) : '—'}
            </span>
          </span>
          <span className="num truncate">
            Ask{' '}
            <span className={item.best_ask_cents != null ? 'text-loss' : 'text-text3'}>
              {item.best_ask_cents != null ? formatUsd(item.best_ask_cents) : '—'}
            </span>
          </span>
        </div>

        <div className="mt-2.5 flex items-center gap-1.5">
          <Link
            to={`${detailPath}?intent=buy`}
            className={cn(buttonClasses('market', 'sm'), 'min-w-0 flex-1')}
            aria-label={`Buy ${item.name}`}
          >
            {item.best_ask_cents != null ? `Buy · ${formatUsd(item.best_ask_cents)}` : 'Place bid'}
          </Link>
          <Tooltip content="Add limit buy to basket">
            <IconButton
              label={`Add ${item.name} to basket`}
              tone="cyan"
              className="border border-line bg-raised/60"
              onClick={addToBasket}
            >
              <ShoppingBasket className="size-4" aria-hidden />
            </IconButton>
          </Tooltip>
          <Link
            to={detailPath}
            className={cn(
              'inline-flex size-9 items-center justify-center rounded-control border border-line bg-raised/60 text-text2 transition-colors hover:border-cyan/40 hover:text-cyan',
            )}
            aria-label={`Open details and chart for ${item.name}`}
            title="Details, book & chart"
          >
            <Plus className="size-4" aria-hidden />
          </Link>
        </div>
      </div>
    </article>
  )
}

export function MarketListRow({ item, watched, watchPending, onToggleWatch }: MarketCardProps) {
  const price = priceLabel(item)
  const variantLine = [item.wear_name, editionLabel(item.edition), item.category_name].filter(Boolean).join(' · ')
  const detailPath = `/market/${encodeURIComponent(item.sku)}`
  return (
    <article
      className="card-surface flex flex-col gap-3 p-3 transition-colors hover:border-line-strong sm:flex-row sm:items-center"
      data-testid="market-list-row"
      data-sku={item.sku}
    >
      <Link
        to={detailPath}
        className="relative flex h-24 w-full shrink-0 items-center justify-center overflow-hidden rounded-xl border border-line sm:w-36"
        style={{ background: `radial-gradient(100% 100% at 50% 0%, ${item.rarity_color}22, #0d1117 72%)` }}
      >
        <ItemImage image={item.image} alt={item.name} className="size-full p-2" glowColor={item.rarity_color} />
        <RarityBar color={item.rarity_color} className="absolute bottom-0" />
      </Link>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <Link to={detailPath} className="font-display text-sm font-semibold text-text hover:text-cyan">
            {item.name}
          </Link>
          <RarityPill label={item.rarity_name} color={item.rarity_color} />
          {item.provenance_eligible && <Badge tone="cyan">Pedigree</Badge>}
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
            Spread {item.spread_bps != null ? formatPercentBps(item.spread_bps, { signed: false, decimals: 1 }) : '—'}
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
          <span className="num text-base font-semibold text-text">{formatUsd(price.primary)}</span>
          {item.discount_vs_reference_bps != null && item.discount_vs_reference_bps > 0 && (
            <Badge tone="gold">{formatDiscountBps(item.discount_vs_reference_bps)}</Badge>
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
          <Link to={`${detailPath}?intent=buy`} className={buttonClasses('market', 'sm')}>
            Buy
          </Link>
        </div>
      </div>
    </article>
  )
}
