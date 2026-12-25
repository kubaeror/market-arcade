import { wearLabel } from '../../lib/catalogFacets'
import { formatFloatMicro, formatPercentBps, formatUsd } from '../../lib/format'
import type { TradeFilters } from '../../lib/tradeFilters'

export interface TradeChip {
  key: string
  label: string
  clear: Partial<TradeFilters>
}

export function activeTradeChips(filters: TradeFilters): TradeChip[] {
  const chips: TradeChip[] = []
  if (filters.search.trim()) {
    chips.push({ key: 'search', label: `Search: ${filters.search.trim()}`, clear: { search: '' } })
  }
  if (filters.category) {
    chips.push({ key: 'category', label: `Category: ${filters.category}`, clear: { category: '' } })
  }
  if (filters.categories) {
    chips.push({
      key: 'categories',
      label: `Categories: ${filters.categories.split(',').join(', ')}`,
      clear: { categories: '' },
    })
  }
  if (filters.wear) {
    chips.push({
      key: 'wear',
      label: `Exterior: ${filters.wear
        .split(',')
        .map((w) => wearLabel(w.trim()) ?? w.trim())
        .join(', ')}`,
      clear: { wear: '' },
    })
  }
  if (filters.edition) {
    chips.push({ key: 'edition', label: `Edition: ${filters.edition}`, clear: { edition: '' } })
  }
  if (filters.rarity) {
    chips.push({ key: 'rarity', label: `Rarity: ${filters.rarity}`, clear: { rarity: '' } })
  }
  if (filters.collection) {
    chips.push({ key: 'collection', label: `Collection: ${filters.collection}`, clear: { collection: '' } })
  }
  if (filters.patternTier) {
    chips.push({ key: 'pattern', label: `Pattern: ${filters.patternTier}`, clear: { patternTier: '' } })
  }
  if (filters.priceMinCents) {
    chips.push({
      key: 'price_min',
      label: `Min ${formatUsd(Number(filters.priceMinCents))}`,
      clear: { priceMinCents: '' },
    })
  }
  if (filters.priceMaxCents) {
    chips.push({
      key: 'price_max',
      label: `Max ${formatUsd(Number(filters.priceMaxCents))}`,
      clear: { priceMaxCents: '' },
    })
  }
  if (filters.minDiscountBps) {
    chips.push({
      key: 'discount',
      label: `Discount ≥ ${formatPercentBps(Number(filters.minDiscountBps), { signed: false, decimals: 0 })}`,
      clear: { minDiscountBps: '' },
    })
  }
  if (filters.onlyBelowSteam) {
    chips.push({ key: 'below_steam', label: 'Below Steam', clear: { onlyBelowSteam: false } })
  }
  if (filters.floatMinMicro) {
    chips.push({
      key: 'float_min',
      label: `Float ≥ ${formatFloatMicro(Number(filters.floatMinMicro))}`,
      clear: { floatMinMicro: '' },
    })
  }
  if (filters.floatMaxMicro) {
    chips.push({
      key: 'float_max',
      label: `Float ≤ ${formatFloatMicro(Number(filters.floatMaxMicro))}`,
      clear: { floatMaxMicro: '' },
    })
  }
  if (filters.hasStickers) {
    chips.push({ key: 'stickers', label: 'With stickers', clear: { hasStickers: false } })
  }
  if (filters.minStickers) {
    chips.push({
      key: 'min_stickers',
      label: `${filters.minStickers}+ stickers`,
      clear: { minStickers: '' },
    })
  }
  if (filters.lock === 'instant') {
    chips.push({ key: 'lock', label: 'Instant only', clear: { lock: 'any' } })
  }
  if (filters.lock === 'locked') {
    chips.push({ key: 'lock', label: 'Locked', clear: { lock: 'any' } })
  }
  if (filters.lock === 'ending_soon') {
    chips.push({ key: 'lock', label: 'Ending soon', clear: { lock: 'any' } })
  }
  if (filters.lock === 'ending_soon' && filters.endingWithinMs) {
    const hours = Math.max(1, Math.round(Number(filters.endingWithinMs) / 3_600_000))
    chips.push({
      key: 'ending_window',
      label: `Unlock within ${hours}h`,
      clear: { endingWithinMs: '' },
    })
  }
  if (filters.favoritesOnly) {
    chips.push({ key: 'favorites', label: 'Favorites only', clear: { favoritesOnly: false } })
  }
  return chips
}
