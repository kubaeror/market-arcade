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
import { cardFromMarketItem } from '../../lib/skinCard'
import { itemDisplayName } from '../../lib/skuDisplay'
import { tradeVariantLine } from '../../lib/trade'
import { Badge, RarityPill } from '../ui/Badge'
import { buttonClasses } from '../ui/buttonClasses'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import { Sparkline } from '../ui/Sparkline'
import { ChangeBadge } from '../ui/Usd'
import { IconButton } from '../ui/IconButton'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { SkinCard } from '../skins/SkinCard'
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
  const data = cardFromMarketItem(item)
  const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
  const price = priceLabel(item)
  const detailPath = `/market/${encodeURIComponent(item.sku)}`
  const discountBps = item.discount_vs_reference_bps
  const variant = item.stackable
    ? 'Stackable'
    : tradeVariantLine({
        kind: data.kind,
        edition: data.edition,
        wear: data.wear,
        float_micro: data.float_micro,
        qty: data.qty,
      })

  const addToBasket = () => {
    const limitPrice = item.best_ask_cents ?? item.reference_price_cents
    basket.addItem(
      { sku: item.sku, name: displayName, image: item.image, rarityColor: item.rarity_color },
      { kind: 'limit', side: 'buy', sku: item.sku, price_cents: limitPrice, qty: 1 },
    )
    toast.success(`${displayName} added as a limit buy @ ${formatUsd(limitPrice)}.`, 'Added to basket')
  }

  return (
    <SkinCard
      mode="market"
      item={data}
      href={detailPath}
      variantLineOverride={variant}
      variantExtra={item.stackable ? item.category_name : null}
      priceText={formatUsd(price.primary)}
      showSteamLine
      promoBadge={
        item.best_ask_cents == null ? null : discountBps != null && discountBps > 0 ? (
          <span className="num rounded-md bg-mint px-1.5 py-0.5 text-[11px] leading-none font-extrabold text-[#06170e] shadow-sm">
            {formatDiscountBps(discountBps)}
          </span>
        ) : discountBps != null && discountBps < 0 ? (
          <span className="num rounded-md border border-line-strong bg-canvas/70 px-1.5 py-0.5 text-[10px] font-semibold text-text2 backdrop-blur">
            +{formatPercentBps(Math.abs(discountBps), { signed: false, decimals: 1 })} over Steam
          </span>
        ) : null
      }
      topBadges={
        item.provenance_eligible ? (
          <span className="inline-flex items-center gap-1 rounded-md border border-lavender-dim/30 bg-canvas/70 px-1.5 py-0.5 text-[9px] font-semibold text-lavender-dim backdrop-blur">
            <ShieldCheck className="size-2.5" aria-hidden /> Pedigree
          </span>
        ) : null
      }
      cornerActions={
        <WatchlistButton
          sku={item.sku}
          displayName={displayName}
          watched={watched}
          pending={watchPending}
          onToggle={onToggleWatch}
        />
      }
      footer={
        <div className="flex items-center gap-1.5">
          <Link
            to={item.best_ask_cents != null ? `${detailPath}?intent=buy` : detailPath}
            className={cn(buttonClasses('primary', 'sm'), 'h-8 min-w-0 flex-1 text-[11.5px]')}
          >
            {item.best_ask_cents != null ? `Buy · ${formatUsd(item.best_ask_cents)}` : 'View item'}
            <span className="sr-only"> {displayName}</span>
          </Link>
          <Tooltip content="Add limit buy to basket">
            <IconButton
              label={`Add ${displayName} to basket`}
              tone="default"
              className="size-8 border border-line bg-raised/70"
              onClick={addToBasket}
            >
              <ShoppingBasket className="size-3.5" aria-hidden />
            </IconButton>
          </Tooltip>
          <Link
            to={detailPath}
            className="inline-flex size-8 items-center justify-center rounded-control border border-line bg-raised/70 text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
            aria-label={`Open details and chart for ${displayName}`}
            title="Details, book & chart"
          >
            <Plus className="size-3.5" aria-hidden />
          </Link>
        </div>
      }
    />
  )
})

export const MarketListRow = memo(function MarketListRow({
  item,
  watched,
  watchPending,
  onToggleWatch,
}: MarketCardProps) {
  const price = priceLabel(item)
  const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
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
          alt={displayName}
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
            title={displayName}
          >
            {displayName}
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
            displayName={displayName}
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
