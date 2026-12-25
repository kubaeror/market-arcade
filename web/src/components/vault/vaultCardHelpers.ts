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

export function maxOrderableQty(item: VaultItemSummary): number {
  const promoUnits = effectivePromoAvailableUnits(item)
  if (promoUnits != null) {
    return Math.min(Math.max(0, item.stock_units), promoUnits)
  }
  return Math.max(0, item.stock_units)
}
