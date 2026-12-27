/** Display-only helpers for Market top-of-book quantities and effective Vault promo availability. */

import type { CampaignItemView, PromoView } from '../api/types'
import { formatQty, formatUsd } from './format'
import { isItemTradable } from './tradability'

interface MarketBookFields {
  best_bid_cents?: number | null
  best_bid_qty?: number | null
  best_ask_cents?: number | null
  best_ask_qty?: number | null
}

function normalizedQty(qty: number | null | undefined): number | null {
  if (qty == null || !Number.isFinite(qty) || qty <= 0) {
    return null
  }
  return qty
}

/** Best-ask quantity when a live ask price exists and qty > 0; otherwise null. */
export function marketBestAskQty(item: MarketBookFields): number | null {
  if (item.best_ask_cents == null) {
    return null
  }
  return normalizedQty(item.best_ask_qty)
}

/** Best-bid quantity when a live bid price exists and qty > 0; otherwise null. */
export function marketBestBidQty(item: MarketBookFields): number | null {
  if (item.best_bid_cents == null) {
    return null
  }
  return normalizedQty(item.best_bid_qty)
}

/** Accessible Market best-ask quantity line, e.g. `12 available at best ask $4.20`. */
export function marketBestAskQtyLabel(item: MarketBookFields): string | null {
  const qty = marketBestAskQty(item)
  if (qty == null || item.best_ask_cents == null) {
    return null
  }
  return `${formatQty(qty)} available at best ask ${formatUsd(item.best_ask_cents)}`
}

interface MarketBulkFields {
  stackable?: boolean
  floatless?: boolean
  bulk_purchasable?: boolean
}

/**
 * Mirrors the server bulk-buy predicate for Market cards: stackables and
 * floatless uniques are quantity-buyable; other unique SKUs route to the
 * detail/instance picker. Legacy payloads without `bulk_purchasable` fall
 * back to `stackable || floatless`.
 */
export function marketItemBulkBuyable(item: MarketBulkFields): boolean {
  if (typeof item.bulk_purchasable === 'boolean') {
    return item.bulk_purchasable
  }
  return item.stackable === true || item.floatless === true
}

/**
 * Maximum quick-buy quantity on a Market card: the live best-ask depth when
 * provided, else 1 for a live ask; 0 when there is no live ask (unavailable).
 */
export function marketCardMaxQty(item: MarketBookFields): number {
  if (item.best_ask_cents == null) {
    return 0
  }
  const qty = marketBestAskQty(item)
  if (qty == null) {
    return 1
  }
  return Math.max(0, Math.floor(qty))
}

interface VaultPromoFields {
  promo?: PromoView | null
  promo_available_units?: number | null
  stock_units?: number
  tradable?: boolean
}

/**
 * Effective purchasable promo units for a Vault item: the server-provided
 * `promo_available_units` (`min(purchasable stock, promo.remaining)`), never
 * the uncapped raw `promo.remaining_qty`. Returns null when there is no active
 * promo or the item is non-tradable (keys, collectibles, souvenir-only stickers).
 */
export function effectivePromoAvailableUnits(item: VaultPromoFields): number | null {
  if (!isItemTradable(item) || !item.promo) {
    return null
  }
  const explicit = item.promo_available_units ?? item.promo.promo_available_units
  if (explicit != null && Number.isFinite(explicit)) {
    return Math.max(0, explicit)
  }
  // Legacy cached payload without the effective field: conservatively cap by
  // tracked stock instead of trusting the raw promo remaining counter.
  const stock = item.stock_units
  if (stock == null || !Number.isFinite(stock)) {
    return 0
  }
  return Math.max(0, Math.min(stock, item.promo.remaining_qty))
}

/** Effective promo units for a campaign/deal row (`0` when sold out/no promo). */
export function campaignPromoAvailableUnits(
  item: Pick<CampaignItemView, 'promo_id' | 'promo_available_units' | 'promo_remaining' | 'stock_units' | 'tradable'>,
): number | null {
  if (!item.promo_id || !isItemTradable(item)) {
    return null
  }
  if (item.promo_available_units != null && Number.isFinite(item.promo_available_units)) {
    return Math.max(0, item.promo_available_units)
  }
  const stock = Number.isFinite(item.stock_units) ? Math.max(0, item.stock_units) : 0
  const remaining = Number.isFinite(item.promo_remaining) ? Math.max(0, item.promo_remaining) : 0
  return Math.min(stock, remaining)
}

/**
 * Legacy campaign fallback when `promo_available_units` is absent: sums the
 * stock-capped effective units of the campaign's tradable promo items instead
 * of trusting the raw campaign `stock_left` counter. Returns null when no
 * tradable promo item can contribute a quantity.
 */
export function campaignFallbackAvailableUnits(items: CampaignItemView[]): number | null {
  let hasPromoItem = false
  let total = 0
  for (const item of items) {
    if (!isItemTradable(item) || !item.promo_id) {
      continue
    }
    hasPromoItem = true
    const effective = campaignPromoAvailableUnits(item)
    total += effective != null ? effective : 0
  }
  return hasPromoItem ? total : null
}

export function promoAvailabilityText(
  effectiveUnits: number | null | undefined,
  qtyLimit?: number | null,
): string | null {
  if (effectiveUnits == null) {
    return null
  }
  if (effectiveUnits <= 0) {
    return 'Promo sold out'
  }
  if (qtyLimit != null && Number.isFinite(qtyLimit) && qtyLimit > 0) {
    return `${formatQty(effectiveUnits)} of ${formatQty(qtyLimit)} left at promo price`
  }
  return `${formatQty(effectiveUnits)} left at promo price`
}

/** Full accessible title/label combining promo stock and price context. */
export function promoAvailabilityLabel(text: string | null, priceCents: number): string | null {
  if (!text) {
    return null
  }
  return `${text} — ${formatUsd(priceCents)} each`
}
