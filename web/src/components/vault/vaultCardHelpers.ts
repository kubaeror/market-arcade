import type { VaultItemSummary } from '../../api/types'
import { editionLabel } from '../../lib/catalogFacets'
import { effectivePromoAvailableUnits } from '../../lib/availability'

export function variantLineFor(item: {
  wear_name?: string | null
  edition?: string | null
  stackable?: boolean
}): string {
  if (item.stackable) {
    return 'Stackable'
  }
  return [item.wear_name, editionLabel(item.edition)].filter(Boolean).join(' · ')
}

/**
 * Vault card/list/detail variant line: stackables show Stackable; floatless
 * bulk uniques always keep an explicit Bulk label alongside wear/edition.
 */
export function vaultVariantLine(item: {
  wear_name?: string | null
  edition?: string | null
  stackable?: boolean
  bulk_purchasable?: boolean
}): string {
  if (item.stackable) {
    return 'Stackable'
  }
  const base = variantLineFor(item)
  if (isBulkUnique(item)) {
    return base ? `${base} · Bulk` : 'Bulk'
  }
  return base
}

export function maxOrderableQty(item: VaultItemSummary): number {
  const promoUnits = effectivePromoAvailableUnits(item)
  if (promoUnits != null) {
    return Math.min(Math.max(0, item.stock_units), promoUnits)
  }
  return Math.max(0, item.stock_units)
}

/**
 * Server predicate mirror (`bulk_purchasable = stackable || floatless unique`).
 * Falls back to `stackable` only for legacy payloads without the additive flag.
 */
export function isBulkPurchasable(item: {
  stackable?: boolean
  bulk_purchasable?: boolean
}): boolean {
  if (typeof item.bulk_purchasable === 'boolean') {
    return item.bulk_purchasable
  }
  return item.stackable === true
}

/** True for floatless unique SKUs bought via quantity lines (not stackable). */
export function isBulkUnique(item: {
  stackable?: boolean
  bulk_purchasable?: boolean
}): boolean {
  return isBulkPurchasable(item) && item.stackable !== true
}

/** Cart line kind for a quantity-purchasable Vault item. */
export function vaultCartLineKind(item: {
  stackable?: boolean
  bulk_purchasable?: boolean
}): 'stack' | 'bulk' {
  return isBulkUnique(item) ? 'bulk' : 'stack'
}
