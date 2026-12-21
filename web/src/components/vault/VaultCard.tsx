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
  formatRateBps,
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
    if (soldOut) {
      return
    }
    if (!item.stackable) {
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

  return (
    <article
      className="group card-surface relative flex flex-col overflow-hidden p-2.5 transition-all duration-200 hover:-translate-y-0.5 hover:border-gold/35 hover:shadow-pop"
      data-testid="vault-card"
      data-sku={item.sku}
    >
      <div
        className="relative aspect-[4/3] overflow-hidden rounded-xl border border-line/80"
        style={{
          background: `radial-gradient(120% 100% at 50% 0%, ${item.rarity_color}26 0%, #0d1117 68%)`,
        }}
      >
        <Link to={detailPath} className="absolute inset-0 z-10" aria-label={`View ${item.name}`} />
        <div className="absolute inset-0 p-3 pt-6 pb-8">
          <ItemImage
            image={item.image}
            alt={item.name}
            className="size-full"
            glowColor={item.rarity_color}
          />
        </div>

        <div className="pointer-events-none absolute top-2 left-2 z-20 flex flex-col items-start gap-1">
          {item.promo ? (
            <span className="inline-flex items-center gap-1 rounded-md border border-gold/45 bg-gold/20 px-1.5 py-0.5 text-[10px] font-bold text-gold backdrop-blur">
              <Flame className="size-2.5" aria-hidden /> PROMO {formatDiscountBps(item.promo.discount_bps)}
            </span>
          ) : discount > 0 ? (
            <span className="rounded-md border border-profit/35 bg-profit/15 px-1.5 py-0.5 text-[10px] font-bold text-profit backdrop-blur">
              {formatDiscountBps(discount)} vs Steam
            </span>
          ) : discount < 0 ? (
            <span className="rounded-md border border-line-strong bg-black/55 px-1.5 py-0.5 text-[10px] font-semibold text-text2 backdrop-blur">
              +{formatRateBps(Math.abs(discount), 1)} over Steam
            </span>
          ) : null}
          {item.provenance_eligible && (
            <span className="rounded-md border border-cyan/30 bg-black/55 px-1.5 py-0.5 text-[9px] font-semibold text-cyan backdrop-blur">
              Pedigree eligible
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
          <span className="max-w-[65%] truncate rounded-md border border-line bg-black/50 px-1.5 py-0.5 text-[10px] text-text2 backdrop-blur">
            {item.stackable
              ? `${formatQty(item.stock_units)} in stock`
              : `${formatQty(item.stock_units)} available`}
          </span>
          <Tooltip content={intake.description}>
            <span
              className={cn(
                'rounded-md border px-1.5 py-0.5 text-[9px] font-semibold backdrop-blur',
                item.intake_state === 'full'
                  ? 'border-loss/40 bg-black/60 text-loss'
                  : item.intake_state === 'limited'
                    ? 'border-warn/35 bg-black/60 text-warn'
                    : item.intake_state === 'reopening'
                      ? 'border-info/35 bg-black/60 text-info'
                      : 'border-profit/35 bg-black/60 text-profit',
              )}
            >
              Intake {intake.shortLabel}
            </span>
          </Tooltip>
        </div>
        <RarityBar color={item.rarity_color} className="absolute inset-x-0 bottom-0 z-20" />
      </div>

      <div className="mt-2.5 flex min-h-0 flex-1 flex-col px-0.5">
        <div className="flex items-start justify-between gap-2">
          <Link
            to={detailPath}
            className="line-clamp-2 min-w-0 font-display text-[13px] leading-snug font-semibold text-text transition-colors hover:text-gold"
            title={item.name}
          >
            {item.name}
          </Link>
          <RarityPill
            label={item.rarity_name}
            color={item.rarity_color}
            className="shrink-0 px-1.5 py-0 text-[10px]"
          />
        </div>

        <div className="mt-1 flex items-center justify-between gap-2 text-[11px]">
          <span className="truncate text-text3">
            {[variantLineFor(item), item.category_name].filter(Boolean).join(' · ')}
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
          <div className="mt-2 rounded-lg border border-gold/25 bg-gold/[0.05] px-2 py-1.5">
            <div className="flex items-center justify-between gap-2 text-[10px]">
              <span className="inline-flex items-center gap-1 font-semibold text-gold">
                <Timer className="size-3" aria-hidden /> Flash deal
              </span>
              <Countdown
                targetMs={item.promo.end_at_ms}
                nowMs={worldTimeMs}
                prefix="ends"
                className="text-gold"
              />
            </div>
            <div className="mt-1 h-1 overflow-hidden rounded-full bg-white/10">
              <div
                className="h-full rounded-full bg-gradient-to-r from-gold to-gold-dim"
                style={{
                  width: `${item.promo.qty_limit > 0 ? Math.min(100, Math.round(((item.promo.qty_limit - item.promo.remaining_qty) / item.promo.qty_limit) * 100)) : 0}%`,
                }}
              />
            </div>
            <p className="num mt-1 text-[10px] text-text3">
              {formatQty(item.promo.remaining_qty)} of {formatQty(item.promo.qty_limit)} promo units left
            </p>
          </div>
        )}

        <div className="mt-2.5 flex items-end justify-between gap-2">
          <div className="min-w-0">
            <p className="text-[10px] tracking-wide text-text3 uppercase">Vault price</p>
            <p className="num text-[18px] leading-tight font-bold tracking-tight text-text">
              {soldOut ? 'Sold out' : formatUsd(item.sale_cents)}
            </p>
            <div className="mt-1 flex flex-wrap items-center gap-1.5">
              <span className="num text-[10px] text-text3">
                Steam{' '}
                <span className="text-text2 line-through decoration-text3/60">
                  {formatUsd(item.reference_price_cents)}
                </span>
              </span>
              {discount > 0 && (
                <span className="num rounded bg-profit/10 px-1 py-px text-[10px] font-medium text-profit">
                  {formatPercentBps(discount, { signed: false, decimals: 1 })} off
                </span>
              )}
            </div>
          </div>
          <div className="shrink-0 text-right text-[10px] text-text3">
            <p className="num">
              Buyback{' '}
              {item.buyback_available && item.buyback_cents != null ? (
                <span className="text-gold">{formatUsd(item.buyback_cents)}</span>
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
                className="min-w-0 flex-1"
              >
                {soldOut ? 'Sold out' : `Buy now · ${formatUsd(item.sale_cents)}`}
              </Button>
              <Tooltip content="Add 1 to VAULT730 cart">
                <IconButton
                  label={`Add ${item.name} to VAULT730 cart`}
                  tone="gold"
                  disabled={soldOut}
                  className="border border-line bg-raised/60"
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
                className={cn(buttonClasses('primary', 'sm'), 'min-w-0 flex-1')}
                aria-label={`${soldOut ? 'Sold out' : 'Choose instance'} — ${item.name}`}
              >
                {soldOut ? 'Sold out' : 'Choose instance'}
              </Link>
              <Link
                to={detailPath}
                className="inline-flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised/60 text-text2 transition-colors hover:border-gold/40 hover:text-gold"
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

export function VaultListRow({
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
    toast.success(`${item.name} added to your VAULT730 cart.`, 'Added to cart')
  }

  return (
    <article
      className="card-surface flex flex-col gap-3 p-3 transition-colors hover:border-gold/35 sm:flex-row sm:items-center"
      data-testid="vault-list-row"
      data-sku={item.sku}
    >
      <Link
        to={detailPath}
        className="relative flex h-24 w-full shrink-0 items-center justify-center overflow-hidden rounded-xl border border-line sm:w-36"
        style={{
          background: `radial-gradient(100% 100% at 50% 0%, ${item.rarity_color}26, #0d1117 72%)`,
        }}
      >
        <ItemImage image={item.image} alt={item.name} className="size-full p-2" glowColor={item.rarity_color} />
        <RarityBar color={item.rarity_color} className="absolute bottom-0" />
        {item.promo && (
          <span className="num absolute top-1.5 left-1.5 rounded border border-gold/40 bg-black/65 px-1.5 py-0.5 text-[10px] font-bold text-gold">
            {formatDiscountBps(item.promo.discount_bps)}
          </span>
        )}
      </Link>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <Link to={detailPath} className="font-display text-sm font-semibold text-text hover:text-gold">
            {item.name}
          </Link>
          <RarityPill label={item.rarity_name} color={item.rarity_color} />
          <Badge tone="neutral">{item.category_name}</Badge>
          {item.provenance_eligible && <Badge tone="cyan">Pedigree</Badge>}
        </div>
        <p className="mt-0.5 text-xs text-text3">
          {[variantLineFor(item), `${formatQty(item.stock_units)} in stock`].join(' · ')}
        </p>
        <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-text3">
          <span className="num">
            Steam <span className="text-text2">{formatUsd(item.reference_price_cents)}</span>
          </span>
          <span className="num">
            Buyback{' '}
            {item.buyback_available && item.buyback_cents != null ? (
              <span className="text-gold">{formatUsd(item.buyback_cents)}</span>
            ) : (
              <span className="text-loss">Off</span>
            )}
          </span>
          <span className="num">
            FVM <span className="text-text2">{formatUsd(item.fvm_cents)}</span>
          </span>
          {item.promo && (
            <Countdown targetMs={item.promo.end_at_ms} nowMs={worldTimeMs} prefix="promo ends" className="text-gold" />
          )}
        </div>
      </div>
      <div className="flex shrink-0 flex-col items-end gap-1 sm:min-w-40">
        <div className="flex items-center gap-1.5">
          <span className="num text-base font-bold text-text">
            {soldOut ? 'Sold out' : formatUsd(item.sale_cents)}
          </span>
          {discount > 0 && <Badge tone="gold">{formatDiscountBps(discount)}</Badge>}
        </div>
        <span className="num text-[10px] text-text3">
          {item.intake_state === 'full'
            ? 'Intake FULL'
            : `Intake ${intakeMeta(item.intake_state).shortLabel}`}
        </span>
        <div className="mt-1 flex items-center gap-1.5">
          <WatchlistButton
            sku={item.sku}
            watched={watched}
            pending={watchPending}
            onToggle={onToggleWatch}
          />
          {item.stackable ? (
            <>
              <Button variant="primary" size="sm" disabled={soldOut} onClick={() => onQuickBuy(item)}>
                Buy now
              </Button>
              <IconButton
                label={`Add ${item.name} to VAULT730 cart`}
                tone="gold"
                disabled={soldOut}
                className="border border-line bg-raised/60"
                onClick={addToCart}
              >
                <ShoppingCart className="size-4" aria-hidden />
              </IconButton>
            </>
          ) : (
            <Link to={detailPath} className={buttonClasses('primary', 'sm')}>
              Choose instance
            </Link>
          )}
        </div>
      </div>
    </article>
  )
}
