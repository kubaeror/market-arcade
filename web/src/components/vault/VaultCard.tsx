import { Link } from 'react-router-dom'
import { Flame, Plus, ShoppingCart, Timer } from 'lucide-react'

import type { VaultItemSummary } from '../../api/types'
import { useVaultCart } from '../../context/VaultCartContext'
import { cn } from '../../lib/cn'
import { editionLabel } from '../../lib/catalogFacets'
import {
  formatDiscountBps,
  formatPercentBps,
  formatQty,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { intakeMeta } from '../../lib/vault'
import { Badge, RarityPill } from '../ui/Badge'
import { Button, buttonClasses } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { WatchlistButton } from '../market/WatchlistButton'

export interface VaultCardProps {
  item: VaultItemSummary
  watched: boolean
  watchPending?: boolean
  onToggleWatch: (sku: string, next: boolean) => void
  worldTimeMs: number
  onQuickBuy: (item: VaultItemSummary) => void
}

export function variantLineFor(item: {
  wear_name?: string | null
  edition?: string | null
  stackable?: boolean
}): string {
  if (item.stackable) {
    return 'Stackable'
  }
  return [item.wear_name, editionLabel(item.edition)].filter(Boolean).join(' · ')
}

export function maxOrderableQty(item: VaultItemSummary): number {
  if (item.promo) {
    return Math.max(0, Math.min(item.stock_units, item.promo.remaining_qty))
  }
  return Math.max(0, item.stock_units)
}

function shortWear(wear: string | null): string | null {
  return wear ? wear.toUpperCase() : null
}

export function VaultCard({
  item,
  watched,
  watchPending,
  onToggleWatch,
  worldTimeMs,
  onQuickBuy,
}: VaultCardProps) {
  const cart = useVaultCart()
  const toast = useToast()
  const detailPath = `/vault/${encodeURIComponent(item.sku)}`
  const orderable = maxOrderableQty(item)
  const soldOut = orderable <= 0
  const intake = intakeMeta(item.intake_state)
  const discount = item.discount_vs_reference_bps

  const addToCart = () => {
    if (soldOut || !item.stackable) {
      return
    }
    cart.addStack({
      sku: item.sku,
      name: item.name,
      image: item.image,
      rarityColor: item.rarity_color,
      variantLine: variantLineFor(item),
      unitPriceCents: item.sale_cents,
      stockLimit: orderable,
      promoId: item.promo?.id ?? null,
    })
    toast.success(
      `${item.name} added to your VAULT730 cart · ${formatUsd(item.sale_cents)} each.`,
      'Added to cart',
    )
  }

  const promoProgressBps = item.promo
    ? item.promo.qty_limit > 0
      ? Math.min(
          10_000,
          Math.round(((item.promo.qty_limit - item.promo.remaining_qty) / item.promo.qty_limit) * 10_000),
        )
      : 0
    : 0

  return (
    <article
      className="group relative flex flex-col overflow-hidden rounded-[12px] border border-line bg-surface transition-all duration-200 hover:-translate-y-0.5 hover:border-purple/45 hover:shadow-pop"
      data-testid="vault-card"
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
          {item.promo ? (
            <span className="num inline-flex items-center gap-1 rounded-md bg-lavender px-1.5 py-0.5 text-[11px] leading-none font-extrabold text-[#14121b] shadow-sm">
              <Flame className="size-3" aria-hidden /> {formatDiscountBps(item.promo.discount_bps)}
            </span>
          ) : discount > 0 ? (
            <span className="num rounded-md bg-mint px-1.5 py-0.5 text-[11px] leading-none font-extrabold text-[#06170e] shadow-sm">
              {formatDiscountBps(discount)}
            </span>
          ) : discount < 0 ? (
            <span className="num rounded-md border border-line-strong bg-canvas/70 px-1.5 py-0.5 text-[10px] font-semibold text-text2 backdrop-blur">
              +{formatPercentBps(Math.abs(discount), { signed: false, decimals: 1 })} over Steam
            </span>
          ) : null}
          {item.provenance_eligible && (
            <span className="rounded-md border border-lavender-dim/30 bg-canvas/70 px-1.5 py-0.5 text-[9px] font-semibold text-lavender-dim backdrop-blur">
              Pedigree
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
            {item.stackable
              ? `${formatQty(item.stock_units)} in stock`
              : `${formatQty(item.stock_units)} available`}
          </span>
          <Tooltip content={intake.description}>
            <span
              className={cn(
                'rounded-md border px-1.5 py-0.5 text-[9px] font-semibold backdrop-blur',
                item.intake_state === 'full'
                  ? 'border-loss/40 bg-canvas/75 text-loss'
                  : item.intake_state === 'limited'
                    ? 'border-warn/35 bg-canvas/75 text-warn'
                    : item.intake_state === 'reopening'
                      ? 'border-info/35 bg-canvas/75 text-info'
                      : 'border-profit/35 bg-canvas/75 text-profit',
              )}
            >
              Intake {intake.shortLabel}
            </span>
          </Tooltip>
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
          <RarityPill
            label={item.rarity_name}
            color={item.rarity_color}
            className="shrink-0 px-1.5 py-0 text-[9.5px]"
          />
        </div>

        <div className="mt-1 flex items-center justify-between gap-2 text-[10.5px]">
          <span className="num truncate text-text3">
            {[shortWear(item.wear), editionLabel(item.edition), item.category_name]
              .filter(Boolean)
              .join(' · ')}
          </span>
          <span
            className={cn(
              'shrink-0 font-medium capitalize',
              item.demand_label === 'heating'
                ? 'text-profit'
                : item.demand_label === 'cooling'
                  ? 'text-loss'
                  : 'text-text3',
            )}
          >
            {humanizeKey(item.demand_label)}
          </span>
        </div>

        {item.promo && (
          <div className="mt-2 rounded-lg border border-purple/30 bg-purple/[0.08] px-2 py-1.5">
            <div className="flex items-center justify-between gap-2 text-[10px]">
              <span className="inline-flex items-center gap-1 font-semibold text-lavender">
                <Timer className="size-3" aria-hidden /> Flash deal
              </span>
              <Countdown
                targetMs={item.promo.end_at_ms}
                nowMs={worldTimeMs}
                prefix="ends"
                className="text-lavender"
              />
            </div>
            <div className="mt-1 h-1 overflow-hidden rounded-full bg-white/10">
              <div
                className="h-full rounded-full bg-gradient-to-r from-purple to-lavender"
                style={{ width: `${promoProgressBps / 100}%` }}
              />
            </div>
            <p className="num mt-1 text-[10px] text-text3">
              {formatQty(item.promo.remaining_qty)} of {formatQty(item.promo.qty_limit)} promo units
              left
            </p>
          </div>
        )}

        <div className="mt-2.5 flex items-end justify-between gap-2">
          <div className="min-w-0">
            <p className="num text-[17px] leading-none font-bold tracking-tight text-white">
              {soldOut ? 'Sold out' : formatUsd(item.sale_cents)}
            </p>
            <div className="mt-1 flex flex-wrap items-center gap-1.5">
              <span className="num text-[10px] text-text3 line-through decoration-text3/60">
                {formatUsd(item.reference_price_cents)}
              </span>
              {discount > 0 && (
                <span className="num text-[10px] font-semibold text-mint">
                  -{formatPercentBps(discount, { signed: false, decimals: 1 })} off
                </span>
              )}
            </div>
          </div>
          <div className="shrink-0 text-right text-[10px] text-text3">
            <p className="num">
              Buyback{' '}
              {item.buyback_available && item.buyback_cents != null ? (
                <span className="text-mint">{formatUsd(item.buyback_cents)}</span>
              ) : (
                <span className="text-loss">Off</span>
              )}
            </p>
            <p className="num mt-0.5">
              FVM <span className="text-text2">{formatUsd(item.fvm_cents)}</span>
            </p>
          </div>
        </div>

        <div className="mt-2.5 flex items-center gap-1.5">
          {item.stackable ? (
            <>
              <Button
                variant="primary"
                size="sm"
                fullWidth
                disabled={soldOut}
                onClick={() => onQuickBuy(item)}
                className="h-9 min-w-0 flex-1 text-[12px]"
              >
                {soldOut ? 'Sold out' : `Buy now · ${formatUsd(item.sale_cents)}`}
              </Button>
              <Tooltip content="Add 1 to VAULT730 cart">
                <IconButton
                  label={`Add ${item.name} to VAULT730 cart`}
                  tone="default"
                  disabled={soldOut}
                  className="size-9 border border-line bg-raised/70"
                  onClick={addToCart}
                >
                  <ShoppingCart className="size-4" aria-hidden />
                </IconButton>
              </Tooltip>
            </>
          ) : (
            <>
              <Link
                to={detailPath}
                className={cn(buttonClasses('primary', 'sm'), 'h-9 min-w-0 flex-1 text-[12px]')}
                aria-label={`${soldOut ? 'Sold out' : 'Choose instance'} — ${item.name}`}
              >
                {soldOut ? 'Sold out' : 'Choose instance'}
              </Link>
              <Link
                to={detailPath}
                className="inline-flex size-9 items-center justify-center rounded-control border border-line bg-raised/70 text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
                aria-label={`Details for ${item.name}`}
              >
                <Plus className="size-4" aria-hidden />
              </Link>
            </>
          )}
        </div>
        {!item.buyback_available && !soldOut && (
          <Badge tone="loss" className="mt-2 self-start text-[10px]">
            Vault not buying ({humanizeKey(item.intake_state)})
          </Badge>
        )}
      </div>
    </article>
  )
}
