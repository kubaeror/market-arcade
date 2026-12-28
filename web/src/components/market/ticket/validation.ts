/**
 * Pure client-side draft validation for the Order Ticket. Server validation
 * remains authoritative; these guards prevent obviously incomplete requests
 * and give inline field errors before calling preview/execute endpoints.
 */

import type { LadderRequest, OrderRequest, OrderSide } from '../../../api/types'
import { parseUsdToCents } from '../../../lib/format'

export interface ValidationOutcome<T> {
  errors: Record<string, string>
  valid: boolean
  request: T | null
}

export function parsePositiveInt(input: string): number | null {
  const trimmed = input.trim()
  if (!/^\d+$/.test(trimmed)) {
    return null
  }
  const value = Number.parseInt(trimmed, 10)
  return Number.isSafeInteger(value) && value > 0 ? value : null
}

function validateSellSelection(
  side: OrderSide,
  unique: boolean,
  _sku: string,
  selectedIds: string[],
  availableStack: number | null,
  qtyInput: string,
  errors: Record<string, string>,
  availableStackReason?: string | null,
): { qty: number; instanceIds?: string[] } | null {
  if (side === 'sell' && unique) {
    if (selectedIds.length === 0) {
      errors.instances = 'Select at least one owned instance to sell.'
      return null
    }
    return { qty: selectedIds.length, instanceIds: [...selectedIds] }
  }
  const qty = parsePositiveInt(qtyInput)
  if (qty == null) {
    errors.qty = 'Enter a whole quantity of at least 1.'
    return null
  }
  if (side === 'sell' && availableStack != null && qty > availableStack) {
    errors.qty = `You only have ${availableStack} available to sell${
      availableStackReason ? ` — ${availableStackReason}` : ''
    }.`
    return null
  }
  return { qty }
}

export function validateLimitTicket(args: {
  sku: string
  side: OrderSide
  price: string
  qty: string
  unique: boolean
  selectedIds: string[]
  availableStack: number | null
  availableStackReason?: string | null
  quoteId?: string | null
}): ValidationOutcome<OrderRequest> {
  const errors: Record<string, string> = {}
  const priceCents = parseUsdToCents(args.price)
  if (priceCents == null) {
    errors.price = 'Enter a limit price greater than $0.00 (max 2 decimals).'
  }
  const selection = validateSellSelection(
    args.side,
    args.unique,
    args.sku,
    args.selectedIds,
    args.availableStack,
    args.qty,
    errors,
    args.availableStackReason,
  )
  if (Object.keys(errors).length > 0 || priceCents == null || !selection) {
    return { errors, valid: false, request: null }
  }
  return {
    errors: {},
    valid: true,
    request: {
      kind: 'limit',
      side: args.side,
      sku: args.sku,
      price_cents: priceCents,
      qty: selection.qty,
      instance_ids: selection.instanceIds ?? null,
      quote_id: args.quoteId ?? null,
    },
  }
}

export function validateMarketTicket(args: {
  sku: string
  side: OrderSide
  qty: string
  unique: boolean
  selectedIds: string[]
  availableStack: number | null
  availableStackReason?: string | null
  quoteId?: string | null
}): ValidationOutcome<OrderRequest> {
  const errors: Record<string, string> = {}
  const selection = validateSellSelection(
    args.side,
    args.unique,
    args.sku,
    args.selectedIds,
    args.availableStack,
    args.qty,
    errors,
    args.availableStackReason,
  )
  if (Object.keys(errors).length > 0 || !selection) {
    return { errors, valid: false, request: null }
  }
  return {
    errors: {},
    valid: true,
    request: {
      kind: 'market',
      side: args.side,
      sku: args.sku,
      qty: selection.qty,
      instance_ids: selection.instanceIds ?? null,
      quote_id: args.quoteId ?? null,
    },
  }
}

export function validateIcebergTicket(args: {
  sku: string
  side: OrderSide
  price: string
  qty: string
  tipQty: string
  unique: boolean
  selectedIds: string[]
  availableStack: number | null
  availableStackReason?: string | null
}): ValidationOutcome<OrderRequest> {
  const errors: Record<string, string> = {}
  const priceCents = parseUsdToCents(args.price)
  if (priceCents == null) {
    errors.price = 'Enter a limit price greater than $0.00 (max 2 decimals).'
  }
  const selection = args.unique && args.side === 'sell'
    ? validateSellSelection('sell', true, args.sku, args.selectedIds, null, '', errors)
    : validateSellSelection(
        args.side,
        false,
        args.sku,
        args.selectedIds,
        args.availableStack,
        args.qty,
        errors,
        args.availableStackReason,
      )
  const tip = parsePositiveInt(args.tipQty)
  if (tip == null) {
    errors.tipQty = 'Enter a whole tip quantity of at least 1.'
  }
  if (selection && selection.qty < 2) {
    errors.qty = 'Iceberg total quantity must be at least 2.'
  }
  if (selection && tip != null && tip >= selection.qty) {
    errors.tipQty = 'Tip must be smaller than the total quantity.'
  }
  if (Object.keys(errors).length > 0 || priceCents == null || !selection || tip == null) {
    return { errors, valid: false, request: null }
  }
  return {
    errors: {},
    valid: true,
    request: {
      kind: 'iceberg',
      side: args.side,
      sku: args.sku,
      price_cents: priceCents,
      qty: selection.qty,
      tip_qty: tip,
      instance_ids: selection.instanceIds ?? null,
    },
  }
}

export function validateLadderTicket(args: {
  sku: string
  side: OrderSide
  totalQty: string
  startPrice: string
  endPrice: string
  steps: string
  distribution: LadderRequest['distribution']
  manualQuantities: string
  unique: boolean
  selectedIds: string[]
  availableStack: number | null
  availableStackReason?: string | null
}): ValidationOutcome<LadderRequest> {
  const errors: Record<string, string> = {}
  const steps = parsePositiveInt(args.steps)
  if (steps == null || steps < 2 || steps > 10) {
    errors.steps = 'Steps must be a whole number from 2 to 10.'
  }
  const startCents = parseUsdToCents(args.startPrice)
  if (startCents == null) {
    errors.startPrice = 'Enter a start price greater than $0.00.'
  }
  const endCents = parseUsdToCents(args.endPrice)
  if (endCents == null) {
    errors.endPrice = 'Enter an end price greater than $0.00.'
  }

  let totalQty: number | null = null
  let instanceIds: string[] | undefined
  if (args.side === 'sell' && args.unique) {
    if (args.selectedIds.length === 0) {
      errors.instances = 'Select owned instances to sell across the ladder.'
    } else {
      totalQty = args.selectedIds.length
      instanceIds = [...args.selectedIds]
    }
  } else {
    totalQty = parsePositiveInt(args.totalQty)
    if (totalQty == null) {
      errors.totalQty = 'Enter a whole total quantity of at least 1.'
    } else if (args.side === 'sell' && args.availableStack != null && totalQty > args.availableStack) {
      errors.totalQty = `You only have ${args.availableStack} available to sell${
        args.availableStackReason ? ` — ${args.availableStackReason}` : ''
      }.`
    }
  }
  if (totalQty != null && steps != null && totalQty < steps) {
    errors.totalQty = `Total quantity must be at least the number of steps (${steps}).`
  }

  let manual: number[] | null = null
  if (args.distribution === 'manual') {
    const parts = args.manualQuantities
      .split(/[\s,]+/)
      .map((part) => part.trim())
      .filter(Boolean)
    const parsed = parts.map((part) => parsePositiveInt(part))
    if (steps != null && parts.length !== steps) {
      errors.quantities = `Enter exactly ${steps} positive quantities (comma or space separated).`
    } else if (parsed.some((value) => value == null)) {
      errors.quantities = 'Every per-step quantity must be a positive whole number.'
    } else {
      manual = parsed as number[]
      if (totalQty != null && manual.reduce((sum, value) => sum + value, 0) !== totalQty) {
        errors.quantities = `Manual quantities must sum to the total quantity (${totalQty}).`
      }
    }
  }

  if (
    Object.keys(errors).length > 0 ||
    steps == null ||
    startCents == null ||
    endCents == null ||
    totalQty == null
  ) {
    return { errors, valid: false, request: null }
  }
  return {
    errors: {},
    valid: true,
    request: {
      side: args.side,
      sku: args.sku,
      total_qty: totalQty,
      start_price_cents: startCents,
      end_price_cents: endCents,
      steps,
      distribution: args.distribution,
      quantities: manual,
      instance_ids: instanceIds ?? null,
    },
  }
}

export type AdvancedOrderKind = 'stop' | 'stop_limit' | 'trailing_stop' | 'pegged'

function parseSignedInt(input: string): number | null {
  const trimmed = input.trim()
  if (!/^-?\d+$/.test(trimmed)) {
    return null
  }
  const value = Number.parseInt(trimmed, 10)
  return Number.isSafeInteger(value) ? value : null
}

export function validateAdvancedTicket(args: {
  sku: string
  side: OrderSide
  kind: AdvancedOrderKind
  price: string
  triggerPrice: string
  triggerOn: 'reference' | 'last' | 'trade'
  trailOffsetBps: string
  pegOffsetBps: string
  maxPeggedOffsetBps: number
  qty: string
  unique: boolean
  selectedIds: string[]
  availableStack: number | null
  availableStackReason?: string | null
}): ValidationOutcome<OrderRequest> {
  const errors: Record<string, string> = {}
  let priceCents: number | null | undefined = null
  if (args.kind === 'stop_limit') {
    priceCents = parseUsdToCents(args.price)
    if (priceCents == null) {
      errors.price = 'Enter a limit price greater than $0.00 (max 2 decimals).'
    }
  }
  let triggerCents: number | null = null
  if (args.kind === 'stop' || args.kind === 'stop_limit') {
    triggerCents = parseUsdToCents(args.triggerPrice)
    if (triggerCents == null) {
      errors.triggerPrice = 'Enter a trigger price greater than $0.00 (max 2 decimals).'
    }
  }
  let trailOffset: number | null = null
  if (args.kind === 'trailing_stop') {
    trailOffset = parsePositiveInt(args.trailOffsetBps)
    if (trailOffset == null || trailOffset > 10_000) {
      errors.trailOffsetBps = 'Enter a trailing distance in bps from 1 to 10000.'
    }
  }
  let pegOffset: number | null = null
  if (args.kind === 'pegged') {
    pegOffset = parseSignedInt(args.pegOffsetBps)
    const limit = Math.abs(Math.trunc(args.maxPeggedOffsetBps))
    if (pegOffset == null) {
      errors.pegOffsetBps = 'Enter a signed whole offset in bps (for example -100).'
    } else if (Math.abs(pegOffset) > limit) {
      errors.pegOffsetBps = `Offset must be within ±${limit} bps of the reference price.`
    }
  }
  const selection = validateSellSelection(
    args.side,
    args.unique,
    args.sku,
    args.selectedIds,
    args.availableStack,
    args.qty,
    errors,
    args.availableStackReason,
  )
  if (Object.keys(errors).length > 0 || !selection) {
    return { errors, valid: false, request: null }
  }
  let request: OrderRequest
  switch (args.kind) {
    case 'stop':
      request = {
        kind: 'stop',
        side: args.side,
        sku: args.sku,
        qty: selection.qty,
        trigger_price_cents: triggerCents,
        trigger_on: args.triggerOn,
        instance_ids: selection.instanceIds ?? null,
      }
      break
    case 'stop_limit':
      request = {
        kind: 'stop_limit',
        side: args.side,
        sku: args.sku,
        price_cents: priceCents,
        qty: selection.qty,
        trigger_price_cents: triggerCents,
        trigger_on: args.triggerOn,
        instance_ids: selection.instanceIds ?? null,
      }
      break
    case 'trailing_stop':
      request = {
        kind: 'trailing_stop',
        side: args.side,
        sku: args.sku,
        qty: selection.qty,
        trail_offset_bps: trailOffset,
        trigger_on: args.triggerOn,
        instance_ids: selection.instanceIds ?? null,
      }
      break
    case 'pegged':
      request = {
        kind: 'pegged',
        side: args.side,
        sku: args.sku,
        qty: selection.qty,
        peg_offset_bps: pegOffset,
        instance_ids: selection.instanceIds ?? null,
      }
      break
  }
  return { errors: {}, valid: true, request }
}

/** Builds the order request sent to `POST /api/market/orders` from a market preview. */
export function withMarketConfirm(result: OrderRequest, confirmPriceCents: number | null): OrderRequest {
  if (result.kind !== 'market') {
    return result
  }
  if (result.side === 'buy') {
    return { ...result, max_price_per_unit_cents: confirmPriceCents, min_price_per_unit_cents: null }
  }
  return { ...result, min_price_per_unit_cents: confirmPriceCents, max_price_per_unit_cents: null }
}

/** Stable key used to detect stale previews after the draft changes. */
export function requestKey(request: unknown): string {
  return JSON.stringify(request)
}
