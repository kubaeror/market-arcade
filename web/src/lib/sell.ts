/** Sell-to-VAULT730 candidate shapes and buyback request builder. */

import type { BuybackLineRequest, InventoryItem } from '../api/types'
import { editionLabel } from './catalogFacets'
import { floatDisplayText } from './floatView'
import { formatUsd, pluralize } from './format'
import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedForMarket,
  isLockedForNonMarket,
} from './locks'
import { isItemTradable } from './tradability'

export interface SellCandidate {
  key: string
  kind: 'instance' | 'stack'
  /** Instance id or stack id. */
  id: string
  sku: string
  name: string
  variantLine: string
  image: string
  rarityColor: string
  /** Optional rarity id used by deterministic bulk preset sorting. */
  rarity?: string
  /** Optional float micro-units used by deterministic bulk preset sorting. */
  floatMicro?: number | null
  /** Maximum units selectable (stack qty or 1 for unique instances). */
  available: number
  /**
   * Blocked for Vault sell (Platform 2): NonMarket lock or listed/escrowed.
   * Market-only locks remain selectable for Vault sell.
   */
  locked: boolean
  lockedMarket?: boolean
  lockedNonMarket?: boolean
  unlockAtMs?: number | null
  lockKind?: string | null
  status: string
  unitValueCents: number
  /** Optional buyback/unit quote hint used for deterministic sell ordering. */
  buybackCents?: number | null
  /** Promo-purchased units are still sellable, with buyback capped and explained. */
  promoPurchase?: boolean
  /** Explicit false for keys, collectibles and souvenir-only stickers; missing = tradable. */
  tradable?: boolean
}

export function sellCandidateFromInventory(item: InventoryItem): SellCandidate {
  const variantParts: string[] = []
  if (item.kind === 'instance') {
    if (item.wear_name) variantParts.push(item.wear_name)
    const edition = editionLabel(item.edition)
    if (edition) variantParts.push(edition)
    const floatText = floatDisplayText({
      floatless: item.floatless,
      float_micro: item.float_micro,
    })
    if (floatText) variantParts.push(`float ${floatText}`)
  } else {
    variantParts.push('Stack')
  }
  return {
    key: `${item.kind}:${item.id}`,
    kind: item.kind === 'stack' ? 'stack' : 'instance',
    id: item.id,
    sku: item.sku,
    name: item.name,
    variantLine: variantParts.join(' · '),
    image: item.image,
    rarityColor: item.rarity_color,
    rarity: item.rarity,
    floatMicro: item.float_micro,
    available: item.kind === 'stack' ? Math.max(1, item.qty) : 1,
    locked: !isAvailableForNonMarket(item),
    lockedMarket: isLockedForMarket(item),
    lockedNonMarket: isLockedForNonMarket(item),
    unlockAtMs: item.unlock_at_ms,
    lockKind: item.lock_kind,
    status: isListedOrEscrowed(item) ? 'listed' : item.status,
    unitValueCents: item.unit_value_cents,
    buybackCents:
      typeof item.buyback_cents === 'number' && Number.isFinite(item.buyback_cents)
        ? item.buyback_cents
        : undefined,
    promoPurchase: item.promo_purchase === true,
    tradable: isItemTradable(item),
  }
}

export interface SellSelectionLine {
  kind: string
  id: string
  sku: string
  qty: number
}

/**
 * Builds the buyback request items: unique instances stay separate lines while
 * repeated stackable SKUs are combined into one line (per the API contract).
 */
export function buildBuybackItems(selection: SellSelectionLine[]): BuybackLineRequest[] {
  const items: BuybackLineRequest[] = []
  const stackTotals = new Map<string, number>()
  for (const line of selection) {
    if (line.qty <= 0) {
      continue
    }
    if (line.kind === 'instance') {
      items.push({ instance_id: line.id, qty: 1 })
    } else {
      stackTotals.set(line.sku, (stackTotals.get(line.sku) ?? 0) + line.qty)
    }
  }
  for (const [sku, qty] of stackTotals.entries()) {
    items.push({ sku, qty })
  }
  return items
}

export const BUYBACK_BLOCKING_ERROR_CODES = [
  'vault_intake_full',
  'vault_buyback_suspended',
  'vault_quota_exceeded',
  'vault_reserve_low',
]

export interface SellCtaState {
  selectedCount: number
  blocked: boolean
  previewLoading: boolean
  previewItemCount?: number | null
  previewTotalCents?: number | null
}

/** Primary Sell-to-VAULT730 button copy across loading/blocked/ready states. */
export function sellToVaultCtaLabel(state: SellCtaState): string {
  const { selectedCount, blocked, previewLoading, previewItemCount, previewTotalCents } = state
  if (selectedCount <= 0) {
    return 'Select items to sell'
  }
  if (blocked) {
    return 'Vault is not buying'
  }
  if (previewLoading) {
    return `Quoting ${pluralize(selectedCount, 'item')}…`
  }
  if (previewItemCount != null && previewTotalCents != null) {
    return `Sell ${pluralize(previewItemCount || selectedCount, 'item')} · ${formatUsd(previewTotalCents)}`
  }
  return `Sell ${pluralize(selectedCount, 'item')}`
}
