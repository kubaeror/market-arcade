import { Link } from 'react-router-dom'
import { Flame } from 'lucide-react'

import type { VaultItemSummary } from '../../api/types'
import { formatDiscountBps, formatUsd } from '../../lib/format'
import {
  effectivePromoAvailableUnits,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import { isItemTradable } from '../../lib/tradability'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Countdown } from '../ui/Countdown'
import { ItemImage } from '../ui/ItemImage'
import { Skeleton } from '../ui/Skeleton'

/** Horizontal strip of active promo SKUs with stock-left bars and countdowns. */
export function FlashDealsStrip({
  items,
  worldTimeMs,
  loading,
}: {
  items: VaultItemSummary[]
  worldTimeMs: number
  loading?: boolean
}) {
  const deals = items
    .filter((item) => item.promo != null && isItemTradable(item))
    .slice(0, 12)

  if (loading && deals.length === 0) {
    return (
      <section aria-label="Flash deals" className="space-y-2">
        <Skeleton className="h-4 w-40" />
        <div className="flex gap-3 overflow-hidden">
          {Array.from({ length: 5 }).map((_, index) => (
            <Skeleton key={index} className="h-[104px] w-[280px] shrink-0 rounded-card" />
          ))}
        </div>
      </section>
    )
  }

  if (deals.length === 0) {
    return null
  }

  return (
    <section aria-label="Flash deals" className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 font-display text-sm font-semibold tracking-tight text-text">
          <span className="flex size-7 items-center justify-center rounded-lg border border-purple/35 bg-purple/15 text-lavender">
            <Flame className="size-3.5" aria-hidden />
          </span>
          Flash Deals
          <span className="text-micro font-normal text-text3">
            limited unit caps · revalidated at checkout
          </span>
        </h2>
        <Link to="/vault?only_sale=1" className="text-micro font-semibold text-lavender hover:underline">
          View all promos
        </Link>
      </div>
      <div className="flex gap-2.5 overflow-x-auto pb-1 scrollbar-none">
        {deals.map((item) => {
          const promo = item.promo!
          const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
          const effectivePromoUnits = effectivePromoAvailableUnits(item)
          const promoText = promoAvailabilityText(effectivePromoUnits, promo.qty_limit)
          const promoLabel = promoAvailabilityLabel(promoText, item.sale_cents)
          const promoHasUnits = effectivePromoUnits != null && effectivePromoUnits > 0
          const allocationProgressBps =
            promo.qty_limit > 0
              ? Math.max(
                  0,
                  Math.min(
                    100,
                    Math.round(
                      ((promo.qty_limit - promo.remaining_qty) / promo.qty_limit) * 100,
                    ),
                  ),
                )
              : 0
          return (
            <Link
              key={item.sku}
              to={`/vault/${encodeURIComponent(item.sku)}`}
              className="group card-surface flex w-[300px] shrink-0 items-center gap-3 p-2 transition-all hover:-translate-y-0.5 hover:border-purple/45"
            >
              <span
                className="relative flex size-[72px] shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                style={{
                  background: `radial-gradient(100% 100% at 50% 0%, ${item.rarity_color}2e, var(--color-hero-to) 72%)`,
                }}
              >
                <ItemImage
                  image={item.image}
                  alt={displayName}
                  className="size-full p-1.5"
                  glowColor={item.rarity_color}
                />
                <span className="num absolute top-1 left-1 rounded border border-purple/45 bg-black/70 px-1 text-micro font-bold text-lavender">
                  {formatDiscountBps(promo.discount_bps)}
                </span>
              </span>
              <span className="min-w-0 flex-1">
                <span
                  className="block truncate font-display text-xs font-semibold text-text group-hover:text-lavender"
                  title={displayName}
                >
                  {displayName}
                </span>
                <span className="mt-0.5 flex items-center gap-1.5">
                  <span className="num text-sm font-bold text-lavender">{formatUsd(item.sale_cents)}</span>
                  <span className="num text-micro text-text3 line-through decoration-text3/60">
                    {formatUsd(item.reference_price_cents)}
                  </span>
                </span>
                <span
                  className="mt-1 block h-1 overflow-hidden rounded-full bg-white/10"
                  role="progressbar"
                  aria-label="Promo allocation progress (raw counters)"
                  aria-valuemin={0}
                  aria-valuemax={Math.max(0, promo.qty_limit)}
                  aria-valuenow={Math.max(0, Math.min(promo.qty_limit, promo.qty_sold))}
                  title={`Promo allocation progress: ${promo.qty_sold} of ${promo.qty_limit} sold (${
                    effectivePromoUnits != null ? `${effectivePromoUnits} currently purchasable` : 'no effective units'
                  })`}
                >
                  <span
                    className="block h-full rounded-full bg-gradient-to-r from-purple to-lavender"
                    style={{ width: `${allocationProgressBps}%` }}
                  />
                </span>
                <span className="mt-1 flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 text-micro text-text3">
                  <span
                    className={`num ${promoHasUnits ? 'text-text3' : 'text-warn'}`}
                    title={promoLabel ?? undefined}
                    aria-label={promoLabel ?? undefined}
                  >
                    {promoText}
                  </span>
                  <Countdown targetMs={promo.end_at_ms} nowMs={worldTimeMs} />
                </span>
              </span>
            </Link>
          )
        })}
      </div>
    </section>
  )
}
