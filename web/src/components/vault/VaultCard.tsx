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
import { cardFromVaultItem } from '../../lib/skinCard'
import { tradeVariantLine } from '../../lib/trade'
import { intakeMeta } from '../../lib/vault'
import { Badge } from '../ui/Badge'
import { Button, buttonClasses } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { IconButton } from '../ui/IconButton'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { SkinCard } from '../skins/SkinCard'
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
  const data = cardFromVaultItem(item)
  const variant = item.stackable
    ? item.category_name || 'Stackable'
    : tradeVariantLine({
        kind: data.kind,
        edition: data.edition,
        wear: data.wear,
        float_micro: data.float_micro,
        qty: data.qty,
      })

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
    <SkinCard
      mode="vault"
      item={data}
      href={detailPath}
      worldTimeMs={worldTimeMs}
      variantLineOverride={variant}
      variantExtra={item.stackable ? item.category_name : null}
      priceText={soldOut ? 'Sold out' : formatUsd(item.sale_cents)}
      showSteamLine={!soldOut}
      topBadges={
        <>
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
        </>
      }
      cornerActions={
        <WatchlistButton
          sku={item.sku}
          watched={watched}
          pending={watchPending}
          onToggle={onToggleWatch}
        />
      }
      meta={
        <>
          <p className="num">
            Buyback{' '}
            {item.buyback_available && item.buyback_cents != null ? (
              <span className="text-mint">{formatUsd(item.buyback_cents)}</span>
            ) : (
              <span className="text-loss">Off</span>
            )}
          </p>
          <p className="num mt-0.5">
            Stock <span className="text-text2">{formatQty(item.stock_units)}</span>
          </p>
          <p
            className={cn(
              'mt-0.5 inline-flex items-center gap-1',
              item.intake_state === 'full'
                ? 'text-loss'
                : item.intake_state === 'limited'
                  ? 'text-warn'
                  : item.intake_state === 'reopening'
                    ? 'text-info'
                    : 'text-profit',
            )}
            title={intake.description}
          >
            Intake {intake.shortLabel}
          </p>
        </>
      }
      footer={
        item.stackable ? (
          <div className="flex items-center gap-1.5">
            <Button
              variant="primary"
              size="sm"
              fullWidth
              disabled={soldOut}
              onClick={() => onQuickBuy(item)}
              className="h-8 min-w-0 flex-1 text-[11.5px]"
            >
              {soldOut ? 'Sold out' : `Buy now · ${formatUsd(item.sale_cents)}`}
            </Button>
            <Tooltip content="Add 1 to VAULT730 cart">
              <IconButton
                label={`Add ${item.name} to VAULT730 cart`}
                tone="default"
                disabled={soldOut}
                className="size-8 border border-line bg-raised/70"
                onClick={addToCart}
              >
                <ShoppingCart className="size-3.5" aria-hidden />
              </IconButton>
            </Tooltip>
          </div>
        ) : (
          <div className="flex items-center gap-1.5">
            <Link
              to={detailPath}
              className={cn(buttonClasses('primary', 'sm'), 'h-8 min-w-0 flex-1 text-[11.5px]')}
              aria-label={`${soldOut ? 'Sold out' : 'Choose instance'} — ${item.name}`}
            >
              {soldOut ? 'Sold out' : 'Choose instance'}
            </Link>
            <Link
              to={detailPath}
              className="inline-flex size-8 items-center justify-center rounded-control border border-line bg-raised/70 text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
              aria-label={`Details for ${item.name}`}
            >
              <Plus className="size-3.5" aria-hidden />
            </Link>
          </div>
        )
      }
    >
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
            {formatQty(item.promo.remaining_qty)} of {formatQty(item.promo.qty_limit)} promo units left
          </p>
        </div>
      )}
      {!item.buyback_available && !soldOut && (
        <Badge tone="loss" className="mt-2 self-start text-[10px]">
          Vault not buying ({humanizeKey(item.intake_state)})
        </Badge>
      )}
      {item.promo_purchase && (
        <span className="sr-only">Promo purchase · capped Vault buyback guard applies</span>
      )}
    </SkinCard>
  )
}
