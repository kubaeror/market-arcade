/** Sell-to-VAULT730 candidate shapes and buyback request builder. */

import type { BuybackLineRequest, InventoryItem } from '../api/types'
import { editionLabel } from './catalogFacets'
import { formatFloatMicro } from './format'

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
  /** Maximum units selectable (stack qty or 1 for unique instances). */
  available: number
  locked: boolean
  status: string
  unitValueCents: number
}

export function sellCandidateFromInventory(item: InventoryItem): SellCandidate {
  const variantParts: string[] = []
  if (item.kind === 'instance') {
    if (item.wear_name) variantParts.push(item.wear_name)
    const edition = editionLabel(item.edition)
    if (edition) variantParts.push(edition)
    if (item.float_micro != null) variantParts.push(`float ${formatFloatMicro(item.float_micro)}`)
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
    available: item.kind === 'stack' ? Math.max(1, item.qty) : 1,
    locked: item.locked || item.status !== 'available',
    status: item.status,
    unitValueCents: item.unit_value_cents,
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
