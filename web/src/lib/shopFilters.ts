/**
 * VAULT730 Shop filter state <-> URL query serialization and API params.
 * Mirrors the shared CS.MONEY trade filter patterns while using only the
 * query parameters supported by `GET /api/exchange/shop/items`.
 */

import type { ShopItemsParams } from '../api/endpoints'
import type { ShopSort } from '../api/types'
import { wearLabel } from './catalogFacets'
import { formatPercentBps, formatUsd } from './format'

export interface ShopFilters {
  search: string
  category: string
  categories: string
  rarity: string
  collection: string
  wear: string
  edition: string
  priceMinCents: string
  priceMaxCents: string
  minDiscountBps: string
  onlyPromo: boolean
  inStock: boolean
  sort: ShopSort
  page: number
  perPage: number
}

export const SHOP_SORTS: Array<{ value: ShopSort; label: string }> = [
  { value: 'name_asc', label: 'Name A–Z' },
  { value: 'name_desc', label: 'Name Z–A' },
  { value: 'price_asc', label: 'Price: low to high' },
  { value: 'price_desc', label: 'Price: high to low' },
  { value: 'discount_desc', label: 'Biggest discount' },
]

export const DEFAULT_SHOP_FILTERS: ShopFilters = {
  search: '',
  category: '',
  categories: '',
  rarity: '',
  collection: '',
  wear: '',
  edition: '',
  priceMinCents: '',
  priceMaxCents: '',
  minDiscountBps: '',
  onlyPromo: false,
  inStock: false,
  sort: 'name_asc',
  page: 1,
  perPage: 24,
}

const SORT_VALUES = new Set<string>(SHOP_SORTS.map((option) => option.value))

export const SHOP_FILTER_QUERY_KEYS = [
  'search',
  'q',
  'category',
  'categories',
  'rarity',
  'collection',
  'wear',
  'edition',
  'only_promo',
  'only_sale',
  'in_stock',
  'min_price_cents',
  'max_price_cents',
  'min_discount_bps',
  'sort',
  'page',
  'per_page',
] as const

function parseCsv(raw: string | null): string {
  if (!raw) {
    return ''
  }
  const seen = new Set<string>()
  const out: string[] = []
  for (const token of raw.split(',')) {
    const value = token.trim()
    if (value && !seen.has(value)) {
      seen.add(value)
      out.push(value)
    }
  }
  return out.join(',')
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

function parseBool(raw: string | null): boolean {
  return raw != null && ['1', 'true'].includes(raw.trim().toLowerCase())
}

/** Parses URL search params into normalized VAULT730 Shop filter state. */
export function parseShopFilters(input: string | URLSearchParams): ShopFilters {
  const params = typeof input === 'string' ? new URLSearchParams(input) : input
  const get = (key: string) => params.get(key)?.trim() ?? ''
  const sortRaw = get('sort')
  const sort = SORT_VALUES.has(sortRaw) ? (sortRaw as ShopSort) : DEFAULT_SHOP_FILTERS.sort
  const pageRaw = Number.parseInt(get('page') || '1', 10)
  const perPageRaw = Number.parseInt(get('per_page') || '24', 10)
  return {
    search: get('search') || get('q'),
    category: get('category'),
    categories: parseCsv(params.get('categories')),
    rarity: get('rarity'),
    collection: get('collection'),
    wear: get('wear').toLowerCase(),
    edition: get('edition').toLowerCase(),
    priceMinCents: parseNonNegativeInt(get('min_price_cents')),
    priceMaxCents: parseNonNegativeInt(get('max_price_cents')),
    minDiscountBps: parseNonNegativeInt(get('min_discount_bps')),
    onlyPromo: parseBool(get('only_promo')) || parseBool(get('only_sale')),
    inStock: parseBool(get('in_stock')),
    sort,
    page: Number.isFinite(pageRaw) && pageRaw > 0 ? pageRaw : 1,
    perPage: Number.isFinite(perPageRaw) && perPageRaw >= 1 ? Math.min(60, perPageRaw) : 24,
  }
}

/** Writes shop filters into URL params, preserving partner/tab/unrelated params. */
export function writeShopFiltersToParams(
  existing: URLSearchParams,
  filters: ShopFilters,
): URLSearchParams {
  const params = new URLSearchParams(existing)
  for (const key of SHOP_FILTER_QUERY_KEYS) {
    params.delete(key)
  }
  if (filters.search.trim()) params.set('search', filters.search.trim())
  if (filters.category) params.set('category', filters.category)
  if (filters.categories) params.set('categories', filters.categories)
  if (filters.rarity) params.set('rarity', filters.rarity)
  if (filters.collection) params.set('collection', filters.collection)
  if (filters.wear) params.set('wear', filters.wear)
  if (filters.edition) params.set('edition', filters.edition)
  if (filters.priceMinCents) params.set('min_price_cents', filters.priceMinCents)
  if (filters.priceMaxCents) params.set('max_price_cents', filters.priceMaxCents)
  if (filters.minDiscountBps) params.set('min_discount_bps', filters.minDiscountBps)
  if (filters.onlyPromo) params.set('only_promo', '1')
  if (filters.inStock) params.set('in_stock', '1')
  if (filters.sort !== DEFAULT_SHOP_FILTERS.sort) params.set('sort', filters.sort)
  if (filters.page > 1) params.set('page', String(filters.page))
  if (filters.perPage !== DEFAULT_SHOP_FILTERS.perPage) {
    params.set('per_page', String(filters.perPage))
  }
  return params
}

/** Converts shop filter state into `/api/exchange/shop/items` query params. */
export function shopFiltersToApiParams(filters: ShopFilters): ShopItemsParams {
  const params: ShopItemsParams = {
    sort: filters.sort,
    page: filters.page,
    per_page: filters.perPage,
  }
  if (filters.search.trim()) params.search = filters.search.trim()
  const categories = filters.categories || filters.category
  if (categories) params.categories = categories
  if (filters.wear) params.wear = filters.wear
  if (filters.edition) params.edition = filters.edition
  if (filters.rarity) params.rarity = filters.rarity
  if (filters.collection) params.collection = filters.collection
  const min = Number.parseInt(filters.priceMinCents, 10)
  const max = Number.parseInt(filters.priceMaxCents, 10)
  if (filters.priceMinCents !== '' && Number.isFinite(min) && min >= 0) {
    params.min_price_cents = min
  }
  if (filters.priceMaxCents !== '' && Number.isFinite(max) && max >= 0) {
    params.max_price_cents = max
  }
  const discount = Number.parseInt(filters.minDiscountBps, 10)
  if (filters.minDiscountBps !== '' && Number.isFinite(discount) && discount > 0) {
    params.min_discount_bps = discount
  }
  if (filters.onlyPromo) params.only_promo = true
  if (filters.inStock) params.in_stock = true
  return params
}

/** Counts active shop filters (excludes sort/page). */
export function activeShopFilterCount(filters: ShopFilters): number {
  let count = 0
  if (filters.search.trim()) count += 1
  if (filters.category || filters.categories) count += 1
  if (filters.wear) count += 1
  if (filters.edition) count += 1
  if (filters.rarity) count += 1
  if (filters.collection) count += 1
  if (filters.priceMinCents) count += 1
  if (filters.priceMaxCents) count += 1
  if (filters.minDiscountBps) count += 1
  if (filters.onlyPromo) count += 1
  if (filters.inStock) count += 1
  return count
}

export interface ShopFilterChip {
  key: string
  label: string
  clear: Partial<ShopFilters>
}

export function activeShopChips(filters: ShopFilters): ShopFilterChip[] {
  const chips: ShopFilterChip[] = []
  if (filters.search.trim()) {
    chips.push({ key: 'search', label: `Search: ${filters.search.trim()}`, clear: { search: '' } })
  }
  const categories = filters.categories || filters.category
  if (categories) {
    chips.push({
      key: 'categories',
      label: `Categories: ${categories.split(',').join(', ')}`,
      clear: { categories: '', category: '' },
    })
  }
  if (filters.wear) {
    chips.push({
      key: 'wear',
      label: `Exterior: ${wearLabel(filters.wear) ?? filters.wear}`,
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
  if (filters.onlyPromo) {
    chips.push({ key: 'only_promo', label: 'On sale only', clear: { onlyPromo: false } })
  }
  if (filters.inStock) {
    chips.push({ key: 'in_stock', label: 'In stock only', clear: { inStock: false } })
  }
  return chips
}
