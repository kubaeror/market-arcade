import { memo, useState } from 'react'
import { Plus, ShoppingBasket } from 'lucide-react'

import type { MarketItemSummary } from '../../api/types'
import { useBasket } from '../../context/basket'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { formatPercentBps, formatQty, formatUsd, humanizeKey } from '../../lib/format'
import {
  marketBestAskQtyLabel,
  marketCardMaxQty,
  marketItemBulkBuyable,
} from '../../lib/availability'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { cardFromMarketItem } from '../../lib/skinCard'
import { itemDisplayName } from '../../lib/skuDisplay'
import { tradeVariantLine } from '../../lib/trade'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ButtonLink } from '../ui/ButtonLink'
import { ChangeBadge } from '../ui/Usd'
import { IconButton } from '../ui/IconButton'
import { Sparkline } from '../ui/Sparkline'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { CardActionBar, CardBadgeSet } from '../skins/CardParts'
import { SkinCard } from '../skins/SkinCard'
import { VaultQtySlider } from '../vault/VaultQtySlider'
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
    : item.floatless
      ? 'Floatless'
      : tradeVariantLine({
          kind: data.kind,
          edition: data.edition,
          wear: data.wear,
          float_micro: data.float_micro,
          qty: data.qty,
        })
  const askQtyLabel = marketBestAskQtyLabel(item)
  const depthLine =
    item.best_bid_source != null ||
    item.best_ask_source != null ||
    (item.bid_depth_units ?? 0) > 0 ||
    (item.ask_depth_units ?? 0) > 0
      ? `Depth ${formatQty(item.bid_depth_units ?? 0)} bid / ${formatQty(item.ask_depth_units ?? 0)} ask · ${item.best_ask_source ?? item.best_bid_source ?? 'book'}`
      : null
  const hasDiscountBadge = item.best_ask_cents != null && discountBps != null && discountBps > 0
  const showBadges = hasDiscountBadge || item.provenance_eligible
  const bulkBuyable = marketItemBulkBuyable(item)
  const maxQty = bulkBuyable ? marketCardMaxQty(item) : 1
  const unavailable = bulkBuyable && (item.best_ask_cents == null || maxQty <= 0)
  const [selectedQty, setSelectedQty] = useState(1)
  useResetOnChange(`${item.sku}:${item.best_ask_cents ?? 'none'}:${maxQty}`, () => {
    setSelectedQty((previous) => Math.min(Math.max(1, previous), Math.max(1, maxQty)))
  })
  const qty = maxQty > 0 ? Math.min(Math.max(1, selectedQty), maxQty) : 1
  const limitPrice = item.best_ask_cents ?? item.reference_price_cents
  const totalCents = limitPrice * qty
  const showQtySlider = bulkBuyable && !unavailable && maxQty > 1

  const addToBasket = (qtyToBuy = 1) => {
    if (unavailable) {
      return
    }
    basket.addItem(
      { sku: item.sku, name: displayName, image: item.image, rarityColor: item.rarity_color },
      { kind: 'limit', side: 'buy', sku: item.sku, price_cents: limitPrice, qty: qtyToBuy },
    )
    toast.success(
      `${displayName}${qtyToBuy > 1 ? ` ×${formatQty(qtyToBuy)}` : ''} added as a limit buy @ ${formatUsd(limitPrice)}.`,
      'Added to basket',
    )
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
      belowPrice={
        askQtyLabel || depthLine ? (
          <div className="mt-1 max-w-full leading-tight">
            {askQtyLabel && (
              <p
                className="num text-micro font-semibold break-words text-mint"
                title={`${askQtyLabel} — ${displayName}`}
              >
                {askQtyLabel}
              </p>
            )}
            {depthLine && (
              <p className="num text-[10px] break-words text-text3" data-testid="market-card-depth">
                {depthLine}
              </p>
            )}
          </div>
        ) : undefined
      }
      topBadges={
        showBadges ? (
          <CardBadgeSet
            discountBps={hasDiscountBadge ? discountBps : null}
            provenanceEligible={item.provenance_eligible}
            pedigreeIcon
          />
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
        <CardActionBar>
          {bulkBuyable ? (
            unavailable ? (
              <Button
                variant="secondary"
                size="sm"
                disabled
                className="h-8 min-w-0 flex-1 px-2.5 text-micro"
              >
                No asks
                <span className="sr-only"> for {displayName}</span>
              </Button>
            ) : (
              <Button
                variant="market"
                size="sm"
                className="h-8 min-w-0 flex-1 px-2.5 text-micro"
                onClick={() => addToBasket(qty)}
              >
                {qty > 1
                  ? `Buy ×${formatQty(qty)} · ${formatUsd(totalCents)}`
                  : `Buy · ${formatUsd(totalCents)}`}
                <span className="sr-only"> {displayName}</span>
              </Button>
            )
          ) : (
            <ButtonLink
              to={item.best_ask_cents != null ? `${detailPath}?intent=buy` : detailPath}
              size="sm"
              className="h-8 min-w-0 flex-1 px-2.5 text-micro"
            >
              {item.best_ask_cents != null ? `Buy · ${formatUsd(item.best_ask_cents)}` : 'View item'}
              <span className="sr-only"> {displayName}</span>
            </ButtonLink>
          )}
          <Tooltip content={`Add limit buy ×${formatQty(qty)} to basket`}>
            <IconButton
              label={`Add ${displayName} to basket`}
              tone="default"
              size="md"
              className="size-8 border border-line bg-raised/70"
              disabled={unavailable}
              onClick={() => addToBasket(qty)}
            >
              <ShoppingBasket className="size-3.5" aria-hidden />
            </IconButton>
          </Tooltip>
          <ButtonLink
            to={detailPath}
            variant="secondary"
            size="sm"
            className="size-8 p-0"
            aria-label={`Open details and chart for ${displayName}`}
            title="Details, book & chart"
          >
            <Plus className="size-3.5" aria-hidden />
          </ButtonLink>
        </CardActionBar>
      }
    >
      {showQtySlider && (
        <VaultQtySlider
          value={qty}
          max={maxQty}
          onChange={setSelectedQty}
          label={displayName}
          disabled={unavailable}
          testIdPrefix="market-qty"
        />
      )}
    </SkinCard>
  )
})

export const MarketListRow = memo(function MarketListRow({
  item,
  watched,
  watchPending,
  onToggleWatch,
}: MarketCardProps) {
  const data = cardFromMarketItem(item)
  const price = priceLabel(item)
  const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
  const variantLine = [
    ...(item.floatless ? ['Floatless'] : []),
    wearLabel(item.wear),
    editionLabel(item.edition),
    item.category_name,
  ]
    .filter(Boolean)
    .join(' · ')
  const detailPath = `/market/${encodeURIComponent(item.sku)}`
  const askQtyLabel = marketBestAskQtyLabel(item)
  const discountBps = item.discount_vs_reference_bps
  const hasDiscountBadge = discountBps != null && discountBps > 0
  const showBadges = hasDiscountBadge || item.provenance_eligible

  return (
    <SkinCard
      mode="market"
      layout="list"
      testId="market-list-row"
      item={data}
      href={detailPath}
      variantLineOverride={variantLine}
      priceText={formatUsd(price.primary)}
      showSteamLine
      topBadges={
        showBadges ? (
          <CardBadgeSet
            discountBps={hasDiscountBadge ? discountBps : null}
            provenanceEligible={item.provenance_eligible}
          />
        ) : null
      }
      belowPrice={
        <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-micro text-text3">
          <span
            className="num"
            title={item.best_bid_source ? `Source: ${item.best_bid_source}` : undefined}
          >
            Bid {item.best_bid_cents != null ? formatUsd(item.best_bid_cents) : '—'}
            {item.best_bid_qty != null ? ` ×${formatQty(item.best_bid_qty)}` : ''}
          </span>
          <span
            className="num"
            title={
              askQtyLabel ?? (item.best_ask_source ? `Source: ${item.best_ask_source}` : undefined)
            }
          >
            {askQtyLabel ??
              `Ask ${item.best_ask_cents != null ? formatUsd(item.best_ask_cents) : '—'}`}
          </span>
          {(item.bid_depth_units != null || item.ask_depth_units != null) && (
            <span className="num" data-testid="market-list-depth">
              Depth {formatQty(item.bid_depth_units ?? 0)}/{formatQty(item.ask_depth_units ?? 0)} ·{' '}
              {item.best_ask_source ?? item.best_bid_source ?? 'book'}
            </span>
          )}
          <span className="num">
            Spread{' '}
            {item.spread_bps != null
              ? formatPercentBps(item.spread_bps, { signed: false, decimals: 1 })
              : '—'}
          </span>
          <span className="num">Vol {formatQty(item.volume_24h_qty)}</span>
          <ChangeBadge bps={item.change_24h_bps} compact />
          {item.demand && <Badge tone="neutral">{humanizeKey(item.demand.label)}</Badge>}
        </div>
      }
      meta={
        item.sparkline.length > 1 ? (
          <Sparkline
            data={item.sparkline}
            positive={(item.change_24h_bps ?? 0) >= 0}
            width={72}
            height={28}
          />
        ) : undefined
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
        <CardActionBar className="justify-end">
          <ButtonLink to={`${detailPath}?intent=buy`} size="sm" className="h-8 text-micro">
            Buy
          </ButtonLink>
        </CardActionBar>
      }
    />
  )
})
