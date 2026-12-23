/**
 * Market catalog filter state <-> URL query serialization (§13.5). URL is the
 * source of truth so refresh, sharing and back/forward all preserve the view.
 */

import type { MarketSort } from '../api/types'
import type { MarketItemsParams } from '../api/endpoints'

export type MarketView = 'grid' | 'list'

export interface MarketFilters {
  search: string
  category: string
  rarity: string
  collection: string
  wear: string
  edition: string
  stickerType: string
  stickerEffect: string
  tournament: string
  team: string
  priceMinCents: string
  priceMaxCents: string
  floatMinMicro: string
  floatMaxMicro: string
  sort: MarketSort
  page: number
  view: MarketView
  onlyDiscounted: boolean
  onlyWithOrders: boolean
  onlyListed: boolean
  perPage: number
}

export const MARKET_SORTS: Array<{ value: MarketSort; label: string }> = [
  { value: 'best_price', label: 'Best prices' },
  { value: 'below_steam', label: 'Below Steam' },
  { value: 'price_to_steam_asc', label: '% of Steam price' },
  { value: 'biggest_discount', label: 'Biggest discount' },
  { value: 'biggest_spread', label: 'Biggest spread' },
  { value: 'newly_listed', label: 'Newly listed' },
  { value: 'top_volume', label: 'Top volume' },
  { value: 'price_asc', label: 'Price: low to high' },
  { value: 'price_desc', label: 'Price: high to low' },
]

export const DEFAULT_MARKET_FILTERS: MarketFilters = {
  search: '',
  category: '',
  rarity: '',
  collection: '',
  wear: '',
  edition: '',
  stickerType: '',
  stickerEffect: '',
  tournament: '',
  team: '',
  priceMinCents: '',
  priceMaxCents: '',
  floatMinMicro: '',
  floatMaxMicro: '',
  sort: 'best_price',
  page: 1,
  view: 'grid',
  onlyDiscounted: false,
  onlyWithOrders: false,
  onlyListed: false,
  perPage: 24,
}

const SORT_VALUES = new Set<string>(MARKET_SORTS.map((option) => option.value))

/**
 * Normalizes sticker taxonomy query values to the catalog tag vocabulary
 * (`lowercase_ascii_snake`), matching the server-side normalization:
 * trimming, ASCII case-folding and collapsing separators to `_`.
 */
export function normalizeTaxonomyValue(raw: string): string {
  let out = ''
  let pendingSeparator = false
  for (const ch of raw.trim()) {
    if (/[A-Za-z0-9]/.test(ch)) {
      if (pendingSeparator && out) {
        out += '_'
      }
      pendingSeparator = false
      out += ch.toLowerCase()
    } else if (out) {
      pendingSeparator = true
    }
  }
  return out
}

function parseNonNegativeInt(raw: string | null): string {
  if (!raw) {
    return ''
  }
  const digits = raw.trim().replace(/[^\d]/g, '')
  if (!digits) {
    return ''
  }
  const value = Number.parseInt(digits, 10)
  return Number.isFinite(value) && value >= 0 ? String(value) : ''
}

/**
 * Parses URL search params into normalized filter state. Unknown sort values
 * fall back to `best_price`; page clamps to >= 1.
 */
export function parseMarketFilters(input: string | URLSearchParams): MarketFilters {
  const params = typeof input === 'string' ? new URLSearchParams(input) : input
  const get = (key: string) => params.get(key)?.trim() ?? ''
  const sortRaw = get('sort')
  const sort = SORT_VALUES.has(sortRaw) ? (sortRaw as MarketSort) : 'best_price'
  const pageRaw = Number.parseInt(get('page') || '1', 10)
  const perPageRaw = Number.parseInt(get('per_page') || '24', 10)
  const view: MarketView = get('view') === 'list' ? 'list' : 'grid'
  return {
    search: get('search'),
    category: get('category'),
    rarity: get('rarity'),
    collection: get('collection'),
    wear: get('wear'),
    edition: get('edition'),
    stickerType: normalizeTaxonomyValue(get('sticker_type')),
    stickerEffect: normalizeTaxonomyValue(get('sticker_effect') || get('effect')),
    tournament: normalizeTaxonomyValue(get('tournament')),
    team: normalizeTaxonomyValue(get('team')),
    priceMinCents: parseNonNegativeInt(get('price_min_cents')),
    priceMaxCents: parseNonNegativeInt(get('price_max_cents')),
    floatMinMicro: parseNonNegativeInt(get('float_min_micro')),
    floatMaxMicro: parseNonNegativeInt(get('float_max_micro')),
    sort,
    page: Number.isFinite(pageRaw) && pageRaw > 0 ? pageRaw : 1,
    view,
    onlyDiscounted: ['1', 'true'].includes(get('only_discounted')),
    onlyWithOrders: ['1', 'true'].includes(get('only_with_orders')),
    onlyListed: ['1', 'true'].includes(get('only_listed')) || ['1', 'true'].includes(get('has_ask')),
    perPage: Number.isFinite(perPageRaw) && perPageRaw >= 1 ? Math.min(100, perPageRaw) : 24,
  }
}

/** Serializes filter state to URLSearchParams, omitting defaults for clean URLs. */
export function marketFiltersToSearch(filters: MarketFilters): URLSearchParams {
  const params = new URLSearchParams()
  if (filters.search.trim()) params.set('search', filters.search.trim())
  if (filters.category) params.set('category', filters.category)
  if (filters.rarity) params.set('rarity', filters.rarity)
  if (filters.collection) params.set('collection', filters.collection)
  if (filters.wear) params.set('wear', filters.wear)
  if (filters.edition) params.set('edition', filters.edition)
  const stickerType = normalizeTaxonomyValue(filters.stickerType)
  const stickerEffect = normalizeTaxonomyValue(filters.stickerEffect)
  const tournament = normalizeTaxonomyValue(filters.tournament)
  const team = normalizeTaxonomyValue(filters.team)
  if (stickerType) params.set('sticker_type', stickerType)
  if (stickerEffect) params.set('sticker_effect', stickerEffect)
  if (tournament) params.set('tournament', tournament)
  if (team) params.set('team', team)
  if (filters.priceMinCents) params.set('price_min_cents', filters.priceMinCents)
  if (filters.priceMaxCents) params.set('price_max_cents', filters.priceMaxCents)
  if (filters.floatMinMicro) params.set('float_min_micro', filters.floatMinMicro)
  if (filters.floatMaxMicro) params.set('float_max_micro', filters.floatMaxMicro)
  if (filters.sort !== DEFAULT_MARKET_FILTERS.sort) params.set('sort', filters.sort)
  if (filters.page > 1) params.set('page', String(filters.page))
  if (filters.view !== DEFAULT_MARKET_FILTERS.view) params.set('view', filters.view)
  if (filters.onlyDiscounted) params.set('only_discounted', '1')
  if (filters.onlyWithOrders) params.set('only_with_orders', '1')
  if (filters.onlyListed) params.set('only_listed', '1')
  if (filters.perPage !== DEFAULT_MARKET_FILTERS.perPage) params.set('per_page', String(filters.perPage))
  return params
}

/** Converts filter state into the API query parameters for `/api/market/items`. */
export function marketFiltersToApiParams(filters: MarketFilters): MarketItemsParams {
  const params: MarketItemsParams = {
    sort: filters.sort,
    page: filters.page,
    per_page: filters.perPage,
  }
  if (filters.search.trim()) params.search = filters.search.trim()
  if (filters.category) params.category = filters.category
  if (filters.rarity) params.rarity = filters.rarity
  if (filters.collection) params.collection = filters.collection
  if (filters.wear) params.wear = filters.wear
  if (filters.edition) params.edition = filters.edition
  const stickerType = normalizeTaxonomyValue(filters.stickerType)
  const stickerEffect = normalizeTaxonomyValue(filters.stickerEffect)
  const tournament = normalizeTaxonomyValue(filters.tournament)
  const team = normalizeTaxonomyValue(filters.team)
  if (stickerType) params.sticker_type = stickerType
  if (stickerEffect) params.sticker_effect = stickerEffect
  if (tournament) params.tournament = tournament
  if (team) params.team = team
  const min = Number.parseInt(filters.priceMinCents, 10)
  const max = Number.parseInt(filters.priceMaxCents, 10)
  if (Number.isFinite(min) && min >= 0 && filters.priceMinCents !== '') {
    params.price_min_cents = min
  }
  if (Number.isFinite(max) && max >= 0 && filters.priceMaxCents !== '') {
    params.price_max_cents = max
  }
  const fmin = Number.parseInt(filters.floatMinMicro, 10)
  const fmax = Number.parseInt(filters.floatMaxMicro, 10)
  if (Number.isFinite(fmin) && fmin >= 0 && filters.floatMinMicro !== '') {
    params.float_min_micro = fmin
  }
  if (Number.isFinite(fmax) && fmax >= 0 && filters.floatMaxMicro !== '') {
    params.float_max_micro = fmax
  }
  if (filters.onlyDiscounted) params.only_discounted = true
  if (filters.onlyWithOrders) params.only_with_orders = true
  if (filters.onlyListed) params.only_listed = true
  return params
}

/** Counts filters that differ from defaults (excludes sort/page/view). */
export function activeMarketFilterCount(filters: MarketFilters): number {
  let count = 0
  if (filters.search.trim()) count += 1
  if (filters.category) count += 1
  if (filters.rarity) count += 1
  if (filters.collection) count += 1
  if (filters.wear) count += 1
  if (filters.edition) count += 1
  if (normalizeTaxonomyValue(filters.stickerType)) count += 1
  if (normalizeTaxonomyValue(filters.stickerEffect)) count += 1
  if (normalizeTaxonomyValue(filters.tournament)) count += 1
  if (normalizeTaxonomyValue(filters.team)) count += 1
  if (filters.priceMinCents) count += 1
  if (filters.priceMaxCents) count += 1
  if (filters.floatMinMicro) count += 1
  if (filters.floatMaxMicro) count += 1
  if (filters.onlyDiscounted) count += 1
  if (filters.onlyWithOrders) count += 1
  if (filters.onlyListed) count += 1
  return count
}

export interface SavedView {
  id: string
  name: string
  filters: MarketFilters
  createdAt: number
}

export function filtersForSavedView(filters: MarketFilters): MarketFilters {
  return { ...filters, page: 1 }
}
