import type { BasketLeg } from '../api/types'
import { formatQty, formatUsd } from './format'

/** Human-readable single-line summary of a basket leg. */
export function describeBasketLeg(leg: BasketLeg): string {
  const side = leg.side ? leg.side[0].toUpperCase() + leg.side.slice(1) : ''
  const qty = leg.qty ? ` ×${formatQty(leg.qty)}` : ''
  if (leg.kind === 'ladder' && leg.ladder) {
    return `${side} ladder ×${formatQty(leg.ladder.total_qty)} · ${leg.ladder.steps} steps · ${formatUsd(leg.ladder.start_price_cents ?? 0)} → ${formatUsd(leg.ladder.end_price_cents ?? 0)}`
  }
  if (leg.kind === 'cancel_order') {
    return `Cancel order ${leg.order_id ?? ''}`
  }
  if (leg.kind === 'cancel_ladder') {
    return `Cancel ladder ${leg.ladder_id ?? ''}`
  }
  const price =
    leg.kind === 'market'
      ? leg.side === 'buy'
        ? leg.max_price_per_unit_cents != null
          ? ` · max ${formatUsd(leg.max_price_per_unit_cents)}`
          : ' · market'
        : leg.min_price_per_unit_cents != null
          ? ` · min ${formatUsd(leg.min_price_per_unit_cents)}`
          : ' · market'
      : leg.price_cents != null
        ? ` @ ${formatUsd(leg.price_cents)}`
        : ''
  const tip = leg.kind === 'iceberg' && leg.tip_qty ? ` · tip ${formatQty(leg.tip_qty)}` : ''
  const kindLabel = leg.kind.charAt(0).toUpperCase() + leg.kind.slice(1)
  return `${kindLabel} ${side}${qty}${price}${tip}`
}

/** Converts a stored basket item's leg to the request shape (drops undefined keys). */
export function cleanBasketLeg(leg: BasketLeg): BasketLeg {
  const out: BasketLeg = { kind: leg.kind }
  if (leg.side !== undefined) out.side = leg.side
  if (leg.sku !== undefined) out.sku = leg.sku
  if (leg.price_cents != null) out.price_cents = leg.price_cents
  if (leg.qty !== undefined) out.qty = leg.qty
  if (leg.tip_qty != null) out.tip_qty = leg.tip_qty
  if (leg.instance_ids && leg.instance_ids.length > 0) out.instance_ids = leg.instance_ids
  if (leg.max_price_per_unit_cents != null) out.max_price_per_unit_cents = leg.max_price_per_unit_cents
  if (leg.min_price_per_unit_cents != null) out.min_price_per_unit_cents = leg.min_price_per_unit_cents
  if (leg.ladder !== undefined) out.ladder = leg.ladder
  if (leg.order_id !== undefined) out.order_id = leg.order_id
  if (leg.ladder_id !== undefined) out.ladder_id = leg.ladder_id
  return out
}
