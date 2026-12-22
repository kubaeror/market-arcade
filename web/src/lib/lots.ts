/** Lot House presentation helpers (countdown, bid increment, discount). */

import type { LotItemView, LotView } from '../api/types'
import { formatCountdown, humanizeKey } from './format'

export function lotKindLabel(kind: string): string {
  switch (kind) {
    case 'bundle_buy_now':
      return 'Bundle lot'
    case 'collector_auction':
      return 'Collector auction'
    case 'liquidation':
      return 'Liquidation lot'
    default:
      return kind.replace(/_/g, ' ')
  }
}

export function lotStatusLabel(status: string): string {
  switch (status) {
    case 'live':
      return 'Live'
    case 'settled':
      return 'Settled'
    case 'unsold':
      return 'Unsold'
    case 'cancelled':
      return 'Cancelled'
    default:
      return status
  }
}

export function lotStatusTone(status: string): 'lavender-dim' | 'profit' | 'neutral' | 'loss' | 'outline' {
  switch (status) {
    case 'live':
      return 'lavender-dim'
    case 'settled':
      return 'profit'
    case 'unsold':
      return 'neutral'
    case 'cancelled':
      return 'loss'
    default:
      return 'outline'
  }
}


/** Server-provided minimum next bid with a safe display fallback. */
export function minNextBidCents(lot: Pick<LotView, 'min_next_bid_cents' | 'status' | 'bid_count' | 'start_price_cents' | 'min_increment_cents' | 'current_price_cents'>): number {
  if (lot.min_next_bid_cents != null) {
    return lot.min_next_bid_cents
  }
  if (lot.status !== 'live') {
    return lot.current_price_cents
  }
  if (lot.bid_count === 0) {
    return lot.start_price_cents
  }
  return lot.current_price_cents + Math.max(0, lot.min_increment_cents)
}

export function lotFvmTotalCents(items: LotItemView[]): number {
  return items.reduce((total, item) => total + item.fvm_cents, 0)
}

/** Display-only discount vs the summed item FVM (positive = cheaper). */
export function lotDiscountBps(priceCents: number | null, fvmTotalCents: number): number | null {
  if (priceCents == null || fvmTotalCents <= 0 || priceCents <= 0) {
    return null
  }
  return Math.round(((fvmTotalCents - priceCents) / fvmTotalCents) * 10_000)
}

/** Live auction countdown label; distinguishes the anti-snipe window. */
export function auctionTimeState(endAtMs: number, nowMs: number): {
  label: string
  remainingMs: number
  endingSoon: boolean
  ended: boolean
} {
  const remainingMs = Math.max(0, endAtMs - nowMs)
  if (remainingMs <= 0) {
    return { label: 'Ended', remainingMs: 0, endingSoon: false, ended: true }
  }
  const endingSoon = remainingMs <= 5 * 60_000
  return {
    label: formatCountdown(remainingMs),
    remainingMs,
    endingSoon,
    ended: false,
  }
}

export function auctionDurationLabel(durationMs: number): string {
  const hours = Math.round(durationMs / 3_600_000)
  if (hours <= 6) {
    return '6 hours'
  }
  if (hours <= 24) {
    return '24 hours'
  }
  const days = Math.round(hours / 24)
  return `${days} days`
}

export const AUCTION_DURATIONS_MS = [
  6 * 3_600_000,
  24 * 3_600_000,
  3 * 86_400_000,
  7 * 86_400_000,
] as const

export interface GroupedLotItem {
  key: string
  sku: string
  kind: string
  qty: number
  fvmCents: number
  positions: number
}

export function groupLotItems(items: LotItemView[]): GroupedLotItem[] {
  const map = new Map<string, GroupedLotItem>()
  for (const item of items) {
    const key = item.kind === 'stack' ? `stack:${item.sku}` : `instance:${item.instance_id ?? item.sku}`
    const existing = map.get(key)
    if (existing) {
      existing.qty += item.qty
      existing.fvmCents += item.fvm_cents
      existing.positions += 1
    } else {
      map.set(key, {
        key,
        sku: item.sku,
        kind: item.kind,
        qty: item.qty,
        fvmCents: item.fvm_cents,
        positions: 1,
      })
    }
  }
  return [...map.values()].sort((a, b) => b.fvmCents - a.fvmCents || a.sku.localeCompare(b.sku))
}

export function lotSellerLabel(lot: Pick<LotView, 'owner_id' | 'owner_profile_id'>, profileId: string): string {
  if (lot.owner_profile_id && lot.owner_profile_id === profileId) {
    return 'You'
  }
  if (lot.owner_profile_id) {
    return `Profile ${lot.owner_profile_id}`
  }
  if (lot.owner_id.startsWith('bot_')) {
    return humanizeKey(lot.owner_id.slice(4))
  }
  if (lot.owner_id.startsWith('contact_')) {
    return humanizeKey(lot.owner_id.slice(8))
  }
  return humanizeKey(lot.owner_id)
}

export function lotSourceFirmLabel(source: string, ownerLabel: string): string {
  const trimmed = source.trim()
  if (!trimmed) {
    return ownerLabel
  }
  const withoutPrefix = trimmed.replace(/^liquidation:/, '')
  if (withoutPrefix.startsWith('bot_')) {
    return humanizeKey(withoutPrefix.slice(4))
  }
  if (withoutPrefix === 'liquidation') {
    return ownerLabel
  }
  return humanizeKey(withoutPrefix)
}
