import type { VaultItemSummary } from '../../api/types'
import { editionLabel } from '../../lib/catalogFacets'
import { isItemTradable } from '../../lib/tradability'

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
  if (item.promo && isItemTradable(item)) {
    return Math.max(0, Math.min(item.stock_units, item.promo.remaining_qty))
  }
  return Math.max(0, item.stock_units)
}
