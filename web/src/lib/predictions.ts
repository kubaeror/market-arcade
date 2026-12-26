/** Formatting and display helpers for Vault Predictions (no odds/price math:
 * every price, fee, payout and outcome comes from the server). */

import { shortRef } from './actorLabels'
import { categoryLabel, intakeStateLabel } from './enumLabels'
import type {
  PredictionPositionRaw,
  PredictionSide,
  PredictionStatus,
  PredictionTradePreview,
} from '../api/types'
import { formatPercentBps, formatQty, formatUsd, formatWorldTime, humanizeKey } from './format'
import { resolveSkuName, type SkuNameSource } from './itemNames'

export function formatSharesMicro(micro: number | null | undefined): string {
  if (micro == null || !Number.isFinite(micro)) {
    return '—'
  }
  const sign = micro < 0 ? '-' : ''
  const abs = Math.abs(Math.trunc(micro))
  const whole = Math.floor(abs / 1_000_000)
  const frac = Math.round((abs % 1_000_000) / 10_000)
  const carry = frac >= 100 ? 1 : 0
  const wholeWithCarry = whole + carry
  const fracPart = carry === 1 ? 0 : frac
  const wholeText = wholeWithCarry.toLocaleString('en-US')
  if (fracPart === 0) {
    return `${sign}${wholeText}`
  }
  return `${sign}${wholeText}.${String(fracPart).padStart(2, '0').replace(/0$/, '')}`
}

/** Converts server price cents (1–99¢, also implied probability %) to "62%". */
export function formatPredictionPercent(priceCents: number): string {
  if (!Number.isFinite(priceCents)) {
    return '—'
  }
  return `${Math.round(priceCents)}%`
}

/**
 * Converts server price cents (1–99¢, also implied probability %) to "62¢".
 *
 * Prediction contract prices are deliberately displayed in cents/`¢` (per-share
 * contract convention, matching implied probability %) rather than USD; this
 * helper and `formatPredictionPercent` are the canonical prediction formatters.
 */
export function formatPredictionCents(priceCents: number): string {
  if (!Number.isFinite(priceCents)) {
    return '—'
  }
  return `${Math.round(priceCents)}¢`
}

export function predictionStatusLabel(
  status: PredictionStatus | string,
  voidPayoutCents?: number | null,
): string {
  switch (status) {
    case 'open':
      return 'Open'
    case 'closed':
      return 'Closed · awaiting resolution'
    case 'resolved':
      return 'Resolved'
    case 'void':
      return voidPayoutCents != null && Number.isFinite(voidPayoutCents)
        ? `Void · ${formatPredictionCents(voidPayoutCents)} / share`
        : 'Void · configured payout'
    default:
      return status
  }
}

/** Status label for a prediction position row (past-close open maps to Closed). */
export function predictionPositionStatusLabel(
  status: string,
  closeAtMs: number,
  worldNowMs: number,
): string {
  if (status === 'open' && closeAtMs <= worldNowMs) {
    return 'Closed'
  }
  return predictionStatusLabel(status)
}

export function predictionStatusTone(
  status: PredictionStatus | string,
): 'info' | 'warn' | 'profit' | 'neutral' {
  switch (status) {
    case 'open':
      return 'info'
    case 'closed':
      return 'warn'
    case 'resolved':
      return 'profit'
    default:
      return 'neutral'
  }
}

export function predictionOutcomeLabel(
  status: PredictionStatus | string,
  outcome: boolean | null | undefined,
  voidPayoutCents?: number | null,
): string {
  if (status === 'void') {
    return voidPayoutCents != null && Number.isFinite(voidPayoutCents)
      ? `Void — ${formatPredictionCents(voidPayoutCents)} per share`
      : 'Void — server-configured payout per share'
  }
  if (outcome === true) {
    return 'YES won — 100¢ per share'
  }
  if (outcome === false) {
    return 'NO won — 100¢ per share'
  }
  return 'Unresolved'
}

export function positionSharesForSide(
  position: PredictionPositionRaw | null | undefined,
  side: PredictionSide,
): number {
  if (!position) {
    return 0
  }
  return side === 'yes' ? position.yes_micro : position.no_micro
}

export interface PredictionBuyPayoff {
  costCents: number
  maxPayoutCents: number
  profitIfWinCents: number
  lossIfLoseCents: number
}

/** Scenario payoff preview for a BUY preview (all figures server-computed). */
export function predictionBuyPayoff(preview: PredictionTradePreview): PredictionBuyPayoff {
  const costCents = preview.total_debit_cents
  const maxPayoutCents = preview.max_payout_cents
  return {
    costCents,
    maxPayoutCents,
    profitIfWinCents: maxPayoutCents - costCents,
    lossIfLoseCents: -costCents,
  }
}

/** Net proceeds for a SELL preview (fee already deducted by the server). */
export function predictionSellProceeds(preview: PredictionTradePreview): number {
  return preview.net_credit_cents
}

/** Parses a decimal share input (up to 6 decimals) into integer micro-shares. */
export function parseSharesInput(input: string): number | null {
  const cleaned = input.trim().replace(/,/g, '')
  if (!/^\d+(\.\d{1,6})?$/.test(cleaned)) {
    return null
  }
  const [whole, fraction = ''] = cleaned.split('.')
  const micro = Number(whole) * 1_000_000 + Number((fraction + '000000').slice(0, 6))
  if (!Number.isSafeInteger(micro) || micro <= 0) {
    return null
  }
  return micro
}

/** Display-only average entry price derived from server cost basis and shares. */
export function positionAvgPriceCents(
  costBasisCents: number,
  sharesMicro: number,
): number | null {
  if (!Number.isFinite(costBasisCents) || sharesMicro <= 0) {
    return null
  }
  return Math.round((costBasisCents * 1_000_000) / sharesMicro)
}

export interface PredictionErrorGuidance {
  title: string
  guidance: string
}

export function predictionErrorGuidance(
  code: string,
  details: Record<string, unknown> = {},
): PredictionErrorGuidance {
  switch (code) {
    case 'market_closed':
      return {
        title: 'Market is closed',
        guidance: 'Trading stops at the close time. Wait for resolution — winning shares settle automatically.',
      }
    case 'insufficient_funds':
      return {
        title: 'Insufficient Vault Balance',
        guidance: `Prediction trades settle in Vault Balance. Lower the amount or add Vault funds first${typeof details.required_cents === 'number' ? '' : '.'}`,
      }
    case 'prediction_cap_exceeded':
      return {
        title: 'Position cap reached',
        guidance: 'Your exposure on this market would exceed the per-profile cap. Try a smaller amount or close part of the position first.',
      }
    case 'insufficient_shares':
      return {
        title: 'Not enough shares',
        guidance: 'You cannot sell more shares than you hold on this side.',
      }
    case 'invalid_prediction':
      return {
        title: 'Invalid trade request',
        guidance: 'Enter a positive amount or share quantity and try again.',
      }
    default:
      return {
        title: 'Prediction trade failed',
        guidance: 'Review the ticket values and try again.',
      }
  }
}

/** Formats one resolver parameter value without leaking raw snake_case or
 * `[object Object]`. Non-scalar values are omitted. */
export function formatPredictionParam(
  key: string,
  value: unknown,
  names?: SkuNameSource,
): string | null {
  if (value == null || value === '') {
    return null
  }
  if (typeof value === 'boolean') {
    return value ? 'Yes' : 'No'
  }
  if (typeof value === 'string') {
    const trimmed = value.trim()
    if (!trimmed) {
      return null
    }
    if (key === 'sku' || key.endsWith('_sku')) {
      return resolveSkuName(trimmed, names)
    }
    if (key === 'target_state') {
      return intakeStateLabel(trimmed)
    }
    if (key === 'category') {
      return categoryLabel(trimmed)
    }
    if (key === 'rival_firm_id' || key === 'profile_id') {
      return shortRef(trimmed)
    }
    if (key.endsWith('_id')) {
      return shortRef(trimmed)
    }
    if (key.endsWith('_ms')) {
      const ms = Number(trimmed)
      return Number.isFinite(ms) ? formatWorldTime(ms) : humanizeKey(trimmed)
    }
    return humanizeKey(trimmed)
  }
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) {
      return null
    }
    if (key.endsWith('_cents')) {
      return formatUsd(value)
    }
    if (key.endsWith('_bps')) {
      return formatPercentBps(value, { signed: false, decimals: 1 })
    }
    if (key.endsWith('_ms')) {
      return formatWorldTime(value)
    }
    return formatQty(value)
  }
  return null
}
