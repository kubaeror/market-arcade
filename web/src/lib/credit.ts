/** Display helpers and user-facing error guidance for VAULT730 Credit.
 * LTV values, limits, collateral values, fees and previews always come from
 * the server; this module only formats and maps structured errors. */

import type { CreditRatesView, InventoryItem } from '../api/types'
import { formatUsd } from './format'
import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedForNonMarket,
} from './locks'
import { isItemTradable } from './tradability'

export type LtvTone = 'safe' | 'warn' | 'danger'

export function formatLtvPercent(ltvBps: number | null | undefined): string {
  if (ltvBps == null || !Number.isFinite(ltvBps)) {
    return '—'
  }
  return `${(ltvBps / 100).toFixed(1)}%`
}

export function ltvTone(
  ltvBps: number | null | undefined,
  rates: Pick<CreditRatesView, 'margin_call_ltv_bps' | 'liquidation_ltv_bps'>,
): LtvTone {
  if (ltvBps == null) {
    return 'safe'
  }
  if (ltvBps >= rates.liquidation_ltv_bps) {
    return 'danger'
  }
  if (ltvBps >= rates.margin_call_ltv_bps) {
    return 'warn'
  }
  return 'safe'
}

/** Clamps a server LTV bps value to a 0–100 gauge percentage. */
export function ltvGaugePercent(ltvBps: number | null | undefined): number {
  if (ltvBps == null || !Number.isFinite(ltvBps)) {
    return 0
  }
  return Math.min(100, Math.max(0, ltvBps / 100))
}

export interface LtvMarker {
  id: 'max' | 'margin' | 'liquidation'
  label: string
  positionPercent: number
  tone: LtvTone
}

/** Threshold markers for the LTV gauge, sourced from server rates. */
export function creditGaugeMarkers(rates: CreditRatesView): LtvMarker[] {
  return [
    {
      id: 'max',
      label: `Max LTV ${formatLtvPercent(rates.effective_max_ltv_bps)}`,
      positionPercent: ltvGaugePercent(rates.effective_max_ltv_bps),
      tone: 'safe',
    },
    {
      id: 'margin',
      label: `Margin call ${formatLtvPercent(rates.margin_call_ltv_bps)}`,
      positionPercent: ltvGaugePercent(rates.margin_call_ltv_bps),
      tone: 'warn',
    },
    {
      id: 'liquidation',
      label: `Liquidation ${formatLtvPercent(rates.liquidation_ltv_bps)}`,
      positionPercent: ltvGaugePercent(rates.liquidation_ltv_bps),
      tone: 'danger',
    },
  ]
}

export interface CreditErrorGuidance {
  code: string
  title: string
  guidance: string
}

/** Maps structured credit API errors to actionable player guidance. */
export function creditErrorGuidance(
  code: string,
  details: Record<string, unknown> = {},
): CreditErrorGuidance {
  const deadline = details.deadline_ms
  switch (code) {
    case 'collateral_locked':
      return {
        code,
        title: 'Collateral is locked',
        guidance:
          'That item is locked on Vault/Trade, listed, escrowed or already pledged. Pick inventory available on Vault/Trade or release it from its current escrow first.',
      }
    case 'ltv_exceeded': {
      const ltv = typeof details.ltv_bps === 'number' ? formatLtvPercent(details.ltv_bps) : null
      const max =
        typeof details.max_ltv_bps === 'number' ? formatLtvPercent(details.max_ltv_bps) : null
      return {
        code,
        title: 'LTV limit exceeded',
        guidance: `This change would push your LTV${ltv ? ` to ${ltv}` : ''} above the${max ? ` ${max}` : ''} limit. Add collateral, repay part of the loan, or borrow less.`,
      }
    }
    case 'margin_grace_active':
      return {
        code,
        title: 'Margin call grace period active',
        guidance: `A margin call is open${typeof deadline === 'number' ? ' until its grace deadline' : ''}. Repay enough to cure the LTV or add collateral; removing collateral is blocked until the grace period is cleared.`,
      }
    case 'house_credit_budget_exceeded': {
      const available =
        typeof details.available_cents === 'number'
          ? ` Only ${formatUsd(details.available_cents)} of house credit budget remains.`
          : ''
      return {
        code,
        title: 'House credit budget temporarily full',
        guidance: `The House Treasury credit pool has limited capacity right now.${available} Try a smaller amount or wait for other loans to repay.`,
      }
    }
    case 'credit_loan_exists':
      return {
        code,
        title: 'One active loan at a time',
        guidance:
          'You already have an active loan. Repay it in full to close it before opening a new one, or adjust this loan with repay / collateral actions.',
      }
    case 'credit_no_loan':
      return {
        code,
        title: 'No active loan',
        guidance: 'There is no open loan to change. Borrow against eligible collateral to start one.',
      }
    case 'insufficient_funds':
      return {
        code,
        title: 'Insufficient Vault Balance',
        guidance:
          'Your Vault Balance cannot cover this repayment. Lower the amount or move value into Vault Balance first.',
      }
    case 'item_locked':
      return {
        code,
        title: 'Item is locked',
        guidance: 'One selected item is locked on Vault/Trade, listed or in another escrow. Choose inventory available on Vault/Trade instead.',
      }
    case 'invalid_collateral':
      return {
        code,
        title: 'Select eligible collateral',
        guidance: 'Pick at least one inventory item unlocked on Vault/Trade, unlisted and not already pledged.',
      }
    case 'invalid_credit_amount':
      return {
        code,
        title: 'Enter a valid amount',
        guidance: 'The amount must be a positive USD value within the displayed limit.',
      }
    default:
      return {
        code,
        title: 'Credit request failed',
        guidance: 'Review the form values and try again.',
      }
  }
}

/** Eligible inventory for new collateral (display filter only). */
export function eligibleCollateralItems(
  items: InventoryItem[],
  pledgedIds: string[],
  nowMs?: number | null,
): InventoryItem[] {
  const pledged = new Set(pledgedIds)
  return items.filter(
    (item) =>
      !pledged.has(item.id) &&
      !isLockedForNonMarket(item, nowMs) &&
      !isListedOrEscrowed(item) &&
      isAvailableForNonMarket(item, nowMs) &&
      isItemTradable(item),
  )
}

export interface CollateralSelectionRequest {
  instance_ids: string[]
  stacks: Array<{ sku: string; qty: number }>
}

/** Maps selected inventory items to the engine collateral request shape. */
export function collateralRequestFromItems(items: InventoryItem[]): CollateralSelectionRequest {
  const instanceIds: string[] = []
  const stacks: Array<{ sku: string; qty: number }> = []
  for (const item of items) {
    if (!isItemTradable(item)) {
      continue
    }
    if (item.instance_id || item.kind === 'instance') {
      instanceIds.push(item.instance_id ?? item.id)
    } else {
      stacks.push({ sku: item.sku, qty: item.qty })
    }
  }
  return { instance_ids: instanceIds, stacks }
}

/** Maps pledged collateral rows back to the engine request shape. */
export function collateralRequestFromPledged(
  items: Array<{ kind: string; id: string; sku: string; qty: number }>,
): CollateralSelectionRequest {
  const instanceIds: string[] = []
  const stacks: Array<{ sku: string; qty: number }> = []
  for (const item of items) {
    if (item.kind === 'instance') {
      instanceIds.push(item.id)
    } else {
      stacks.push({ sku: item.sku, qty: item.qty })
    }
  }
  return { instance_ids: instanceIds, stacks }
}
