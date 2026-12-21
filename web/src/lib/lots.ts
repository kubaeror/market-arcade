/** Lot House presentation helpers (countdown, bid increment, discount). */

import type { LotItemView, LotView } from '../api/types'
import { formatCountdown } from './format'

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

export function lotStatusTone(status: string): 'cyan' | 'profit' | 'neutral' | 'loss' | 'outline' {
  switch (status) {
    case 'live':
      return 'cyan'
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

/**
 * Fallback increment rule mirroring the design document for display when an
 * API payload omits `min_increment_cents`: max($0.50, 2% of current price).
 * The server always validates the actual bid amount.
 */
export function fallbackMinIncrementCents(currentPriceCents: number): number {
  return Math.max(50, Math.round(currentPriceCents * 0.02))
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
