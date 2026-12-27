/**
 * VAULT730 Shop trade mode presentation and request helpers (server values
 * only — the browser formats authoritative server quotes and never derives
 * prices, balances or conflicts on its own).
 */

import { errorMessage, isApiError } from '../api/client'
import type {
  CheckoutChange,
  ShopCatalogItem,
  ShopGiveStackLine,
  ShopReceiveItemRequest,
  ShopTradeIssue,
  ShopTradePreview,
  ShopTradeRequest,
} from '../api/types'
import {
  effectivePromoAvailableUnits,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from './availability'
import { formatUsd } from './format'
import { lockErrorMessage } from './locks'
import { itemDisplayName } from './skuDisplay'
import type { SkinCardData } from './skinCard'
import { tradeVariantLine } from './trade'
import type { ItemSelection } from './items'

export interface ShopStackPick {
  sku: string
  qty: number
  expectedUnitPriceCents: number | null
}

export interface ShopInstancePick {
  sku: string
  instance_id: string
  expectedUnitPriceCents: number | null
  sale_cents: number
  float_micro: number | null
  floatless?: boolean
  wear: string | null
  pattern_label: string | null
  pattern_tier?: string | null
  name?: string
}

export interface ShopExpectationSnapshot {
  termsKey: string
  linePrices: Record<string, number>
  giveValueCents: number
  receiveValueCents: number
  topupCents: number
}

export function stackLineKey(sku: string): string {
  return `stack:${sku}`
}

export function instanceLineKey(instanceId: string): string {
  return `instance:${instanceId}`
}

export function normalizeGiveStacks(stacks: ShopGiveStackLine[]): ShopGiveStackLine[] {
  const totals = new Map<string, number>()
  for (const line of stacks) {
    if (!line.sku || line.qty <= 0) {
      continue
    }
    totals.set(line.sku, (totals.get(line.sku) ?? 0) + line.qty)
  }
  return [...totals.entries()]
    .map(([sku, qty]) => ({ sku, qty }))
    .sort((a, b) => a.sku.localeCompare(b.sku))
}

/** Stable identity for the current give/receive selection, ignoring expectations. */
export function shopTermsKey(
  give: ItemSelection,
  stacks: ShopStackPick[],
  instances: ShopInstancePick[],
): string {
  return JSON.stringify({
    give_instances: [...give.instances].sort(),
    give_stacks: normalizeGiveStacks(give.stacks),
    receive_stacks: stacks
      .filter((line) => line.qty > 0)
      .map((line) => ({ sku: line.sku, qty: line.qty }))
      .sort((a, b) => a.sku.localeCompare(b.sku)),
    receive_instances: instances
      .map((line) => ({ instance_id: line.instance_id, sku: line.sku }))
      .sort((a, b) => a.instance_id.localeCompare(b.instance_id)),
  })
}

export interface BuildShopRequestInput {
  give: ItemSelection
  stacks: ShopStackPick[]
  instances: ShopInstancePick[]
  snapshot: ShopExpectationSnapshot | null
  includeTotals?: boolean
}

/**
 * Builds the exact `ShopTradeRequest`. Every receive line always carries the
 * last-seen `expected_unit_price_cents`; total expectations are attached when
 * the latest preview/evaluation snapshot matches the current selection.
 */
export function buildShopTradeRequest({
  give,
  stacks,
  instances,
  snapshot,
  includeTotals = true,
}: BuildShopRequestInput): ShopTradeRequest {
  const termsKey = shopTermsKey(give, stacks, instances)
  const receiveItems: ShopReceiveItemRequest[] = []
  for (const line of [...stacks]
    .filter((entry) => entry.qty > 0)
    .sort((a, b) => a.sku.localeCompare(b.sku))) {
    const expected =
      snapshot?.linePrices[stackLineKey(line.sku)] ?? line.expectedUnitPriceCents ?? undefined
    receiveItems.push({
      sku: line.sku,
      qty: line.qty,
      ...(expected != null ? { expected_unit_price_cents: expected } : {}),
    })
  }
  for (const line of [...instances].sort((a, b) =>
    a.instance_id.localeCompare(b.instance_id),
  )) {
    const expected =
      snapshot?.linePrices[instanceLineKey(line.instance_id)] ??
      line.expectedUnitPriceCents ??
      line.sale_cents
    receiveItems.push({
      instance_id: line.instance_id,
      qty: 1,
      ...(expected != null ? { expected_unit_price_cents: expected } : {}),
    })
  }
  const includeSnapshotTotals =
    includeTotals && snapshot != null && snapshot.termsKey === termsKey
  const request: ShopTradeRequest = {
    give_instances: [...give.instances].sort(),
    give_stacks: normalizeGiveStacks(give.stacks),
    receive_items: receiveItems,
  }
  if (includeSnapshotTotals) {
    request.expected_give_value_cents = snapshot.giveValueCents
    request.expected_receive_value_cents = snapshot.receiveValueCents
    request.expected_topup_cents = snapshot.topupCents
  }
  return request
}

/** Extracts the latest authoritative snapshot from a clean preview response. */
export function snapshotFromPreview(
  preview: ShopTradePreview,
  termsKey: string,
  previous: ShopExpectationSnapshot | null,
): ShopExpectationSnapshot {
  const linePrices: Record<string, number> = {}
  for (const line of preview.receive_lines) {
    // Bulk floatless lines behave like stack quantities and key by SKU.
    const key =
      line.kind === 'instance' && line.instance_id
        ? instanceLineKey(line.instance_id)
        : stackLineKey(line.sku)
    linePrices[key] = line.unit_price_cents
  }
  // Preserve prior prices only for lines explicitly listed as changed and absent
  // from the response; removed selection lines must not retain stale SKUs.
  if (previous) {
    const seen = new Set(Object.keys(linePrices))
    for (const change of preview.changed_lines) {
      const key =
        change.instance_id != null
          ? instanceLineKey(change.instance_id)
          : stackLineKey(change.sku)
      if (!seen.has(key) && previous.linePrices[key] != null) {
        linePrices[key] = previous.linePrices[key]
      }
    }
  }
  return {
    termsKey,
    linePrices,
    giveValueCents: preview.give_value_cents,
    receiveValueCents: preview.receive_value_cents,
    topupCents: preview.required_topup_cents,
  }
}

export function newShopIdempotencyKey(): string {
  const uuid =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`
  return `shop-${uuid}`
}

/**
 * Mirrors the server `bulk_purchasable` predicate for shop items: stackables
 * and floatless uniques are bought with quantity steppers, not instance pickers.
 */
export function shopItemBulkPurchasable(item: {
  stackable?: boolean
  bulk_purchasable?: boolean
}): boolean {
  if (typeof item.bulk_purchasable === 'boolean') {
    return item.bulk_purchasable
  }
  return item.stackable === true
}

/** CS.MONEY card adapter for a shop catalog SKU. */
export function cardFromShopItem(item: ShopCatalogItem): SkinCardData {
  const name = itemDisplayName({
    name: item.name,
    base_name: item.base_name,
    sku: item.sku,
  })
  const discount = item.discount_vs_reference_bps
  const bulkPurchasable = shopItemBulkPurchasable(item)
  return {
    kind: bulkPurchasable ? (item.stackable ? 'stack' : 'bulk') : 'instance',
    instance_id: null,
    sku: item.sku,
    qty: 1,
    name,
    base_name: item.base_name,
    image: item.image,
    rarity: item.rarity,
    rarity_color: item.rarity_color,
    rarity_name: item.rarity_name,
    category: item.category,
    category_name: item.category_name,
    collection_name: item.collection_name ?? null,
    wear: item.wear ?? null,
    wear_name: item.wear_name ?? null,
    edition: item.edition ?? null,
    float_micro: null,
    floatless: item.floatless === true,
    pattern_tier: null,
    pattern_label: null,
    pattern_seed: null,
    stickers: [],
    sticker_count: 0,
    price_cents: item.sale_cents,
    fvm_cents: item.fvm_cents,
    reference_price_cents: item.reference_price_cents,
    discount_vs_reference_bps: discount,
    below_steam: Boolean(item.in_stock && discount > 0 && item.sale_cents < item.reference_price_cents),
    locked: !item.in_stock,
    promo_purchase: Boolean(item.promo),
  }
}

export function shopPromoEffectiveUnits(item: ShopCatalogItem): number | null {
  return effectivePromoAvailableUnits(item)
}

export function shopPromoText(item: ShopCatalogItem): string | null {
  if (!item.promo) {
    return null
  }
  const units = shopPromoEffectiveUnits(item)
  return promoAvailabilityText(units, item.promo_qty_limit ?? item.promo.qty_limit)
}

export function shopPromoLabel(item: ShopCatalogItem): string | null {
  const text = shopPromoText(item)
  return promoAvailabilityLabel(text, item.sale_cents)
}

export function shopPromoDiscountBps(item: ShopCatalogItem): number | null {
  if (!item.promo) {
    return null
  }
  return item.promo_discount_bps ?? item.promo.discount_bps ?? 0
}

export function shopPromoEndsAtMs(item: ShopCatalogItem): number | null {
  return item.promo_end_at_ms ?? item.promo?.end_at_ms ?? null
}

export function shopCardIssueReason(reason: string | null | undefined): string {
  switch (reason) {
    case 'out_of_stock':
      return 'Out of stock'
    case 'promo_changed':
      return 'Promo allocation changed'
    case 'instance_unavailable':
      return 'Selected instance unavailable'
    default:
      return reason ? 'No longer available' : ''
  }
}

export function shopNoPayoutWarning(
  preview: Pick<
    ShopTradePreview,
    'give_exceeds_receive' | 'give_value_cents' | 'receive_value_cents' | 'excess_give_value_cents'
  > | null | undefined,
): string | null {
  if (!preview?.give_exceeds_receive) {
    return null
  }
  return `No payout: giving ${formatUsd(preview.give_value_cents)} exceeds receiving ${formatUsd(
    preview.receive_value_cents,
  )}. VAULT730 Shop never pays cash or Vault Balance — add shop items or remove give items.`
}

export function shopInsufficientFundsWarning(
  preview: Pick<
    ShopTradePreview,
    'sufficient_balance' | 'shortfall_cents' | 'required_topup_cents'
  > | null | undefined,
): string | null {
  if (!preview || preview.sufficient_balance) {
    return null
  }
  return `Vault Balance is ${formatUsd(preview.shortfall_cents)} short of the ${formatUsd(
    preview.required_topup_cents,
  )} top-up. Market Balance is never used.`
}

export function shopPreviewWarnings(preview: ShopTradePreview | null | undefined): string[] {
  if (!preview) {
    return []
  }
  const warnings: string[] = []
  const noPayout = shopNoPayoutWarning(preview)
  if (noPayout) {
    warnings.push(noPayout)
  }
  if (!preview.all_available || preview.receive_lines.some((line) => !line.valid)) {
    warnings.push('Some selected shop items are out of stock, promo allocation changed or unavailable.')
  }
  const funds = shopInsufficientFundsWarning(preview)
  if (funds) {
    warnings.push(funds)
  }
  if (isShopRevalidatable(preview)) {
    warnings.push(
      'Prices or totals changed since your last preview — accept the updated prices before executing.',
    )
  }
  return warnings
}

export const SHOP_REVALIDATE_REASONS = new Set([
  'price_changed',
  'total_changed',
  'give_value_changed',
  'topup_changed',
])

export function isShopRevalidatable(
  preview: Pick<ShopTradePreview, 'changed_lines'> | null | undefined,
): boolean {
  return Boolean(preview?.changed_lines.some((line) => SHOP_REVALIDATE_REASONS.has(line.reason)))
}

function shopSkuName(
  sku: string | null | undefined,
  displayName: string | null | undefined,
  nameForSku?: (sku: string) => string | undefined,
): string {
  const trimmed = sku?.trim() ?? ''
  return itemDisplayName({
    display_name: displayName,
    name: trimmed ? nameForSku?.(trimmed) : undefined,
    sku: trimmed,
  })
}

export function shopChangeText(
  change: CheckoutChange,
  nameForSku?: (sku: string) => string | undefined,
): string {
  const expected =
    change.expected_unit_price_cents != null ? formatUsd(change.expected_unit_price_cents) : '—'
  const current = formatUsd(change.current_unit_price_cents)
  const itemName = shopSkuName(change.sku, change.display_name, nameForSku)
  switch (change.reason) {
    case 'price_changed':
      return `${itemName}: price changed from ${expected} to ${current}`
    case 'total_changed':
      return `Shop total changed from ${expected} to ${current}`
    case 'give_value_changed':
      return `Give value changed from ${expected} to ${current}`
    case 'topup_changed':
      return `Required Vault top-up changed from ${expected} to ${current}`
    case 'out_of_stock':
      return `${itemName} is out of stock (${change.available} available)`
    case 'promo_changed':
      return `Promo allocation for ${itemName} changed (${change.available} available)`
    case 'instance_unavailable':
      return `Selected instance for ${itemName} is no longer available`
    default:
      return `${itemName} changed`
  }
}

export function shopIssueLabel(
  issue: ShopTradeIssue,
  nameForSku?: (sku: string) => string | undefined,
): string {
  const itemName = shopSkuName(issue.sku, issue.display_name, nameForSku)
  switch (issue.code) {
    case 'insufficient_shop_value':
      return 'Give value exceeds receive value — no payout is made for excess give value.'
    case 'insufficient_funds':
      return 'Vault Balance cannot cover the required top-up.'
    case 'out_of_stock':
      return `${itemName} is out of stock.`
    case 'promo_changed':
      return `Promo allocation for ${itemName} changed.`
    case 'instance_unavailable':
      return 'The selected shop instance is no longer available.'
    case 'price_changed':
      return `${itemName} price changed.`
    case 'shop_trade_conflict':
      return 'Prices, totals, promo or stock changed. Review the updated quote before confirming.'
    default:
      return 'Review the shop trade quote before confirming.'
  }
}

export interface ShopErrorDetails {
  title: string
  message: string
  code: string | null
}

export function shopErrorDetails(error: unknown): ShopErrorDetails {
  if (!isApiError(error)) {
    return { title: 'Shop trade failed', message: errorMessage(error), code: null }
  }
  switch (error.code) {
    case 'shop_trade_conflict':
      return {
        title: 'Shop trade conflict',
        message:
          'Prices, totals, promo or stock changed since the preview. Review the updated quote and confirm again.',
        code: error.code,
      }
    case 'insufficient_shop_value':
      return {
        title: 'No payout on shop trades',
        message:
          'Give-side value exceeds receive-side value. VAULT730 Shop never pays out cash or balance — add shop items or remove give items.',
        code: error.code,
      }
    case 'insufficient_funds': {
      const required = error.extra<number>('required_cents')
      const available = error.extra<number>('available_cents')
      const message =
        required != null && available != null
          ? `Vault Balance ${formatUsd(available)} cannot cover the ${formatUsd(required)} top-up. Market Balance is never used.`
          : 'Vault Balance cannot cover the required top-up. Market Balance is never used.'
      return { title: 'Not enough Vault Balance', message, code: error.code }
    }
    case 'item_not_tradable':
      return { title: 'Item not tradable', message: errorMessage(error), code: error.code }
    case 'idempotency_key_reused':
      return {
        title: 'Request key reused',
        message: 'The previous request key belonged to a different trade. Retry to send a fresh request.',
        code: error.code,
      }
    case 'item_locked':
      return {
        title: 'Item locked on Vault/Trade',
        message: lockErrorMessage(error, 'non_market') ?? errorMessage(error),
        code: error.code,
      }
    case 'collateral_locked':
      return { title: 'Item collateralized', message: errorMessage(error), code: error.code }
    case 'instance_not_found':
      return { title: 'Instance unavailable', message: errorMessage(error), code: error.code }
    case 'sku_not_found':
      return { title: 'Item unavailable', message: errorMessage(error), code: error.code }
    default:
      return { title: 'Shop trade failed', message: errorMessage(error), code: error.code }
  }
}

export function shopConflictChanges(error: unknown): CheckoutChange[] {
  if (!isApiError(error) || error.code !== 'shop_trade_conflict') {
    return []
  }
  const changes = error.extra<CheckoutChange[]>('changed_lines')
  return Array.isArray(changes) ? changes : []
}

export function shopGiveLineLabel(
  line: { sku: string; display_name?: string | null; instance_id?: string | null },
  names?: Map<string, string>,
): string {
  if (line.instance_id) {
    const fromInstance = names?.get(`instance:${line.instance_id}`)
    if (fromInstance) {
      return fromInstance
    }
  }
  const fromSku = names?.get(`sku:${line.sku}`)
  if (fromSku) {
    return fromSku
  }
  return itemDisplayName({ display_name: line.display_name, sku: line.sku })
}

export function shopReceiveLineLabel(
  line: { sku: string; display_name?: string | null; instance_id?: string | null },
  names?: Map<string, string>,
): string {
  if (line.instance_id) {
    const fromInstance = names?.get(`instance:${line.instance_id}`)
    if (fromInstance) {
      return fromInstance
    }
  }
  const fromSku = names?.get(`sku:${line.sku}`)
  if (fromSku) {
    return fromSku
  }
  return itemDisplayName({ display_name: line.display_name, sku: line.sku })
}

/** Builds name lookup keys used by shop summaries/confirm dialogs. */
export function addShopName(
  map: Map<string, string>,
  entry: { sku: string; instance_id?: string | null; name?: string | null },
  fallback?: string,
): void {
  const label = entry.name?.trim() || fallback
  if (!label) {
    return
  }
  if (entry.instance_id) {
    map.set(`instance:${entry.instance_id}`, label)
  }
  if (!map.has(`sku:${entry.sku}`)) {
    map.set(`sku:${entry.sku}`, label)
  }
}

export function shopVariantLine(item: ShopCatalogItem): string {
  if (item.stackable) {
    return 'Stackable'
  }
  if (shopItemBulkPurchasable(item)) {
    return 'Bulk'
  }
  return tradeVariantLine({
    kind: 'instance',
    edition: item.edition ?? null,
    wear: item.wear ?? null,
    float_micro: null,
    qty: 1,
  })
}
