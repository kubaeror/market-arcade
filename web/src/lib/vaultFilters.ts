/**
 * VAULT730 storefront filter state <-> URL query serialization. Mirrors the
 * shared Market filter vocabulary and adds `On sale`, `In stock`,
 * `Discount ≥ X%` and intake state. The URL is the source of truth.
 */

import type { VaultSort } from '../api/types'
import type { VaultItemsParams } from '../api/endpoints'

export type VaultView = 'grid' | 'list'

export interface VaultFilters {
  search: string
  category: string
  rarity: string
  collection: string
  wear: string
  edition: string
  priceMinCents: string
  priceMaxCents: string
  minDiscountBps: string
  onlySale: boolean
  inStock: boolean
  intakeState: string
  campaign: string
  sort: VaultSort
  page: number
  view: VaultView
  perPage: number
}

export const VAULT_SORTS: Array<{ value: VaultSort; label: string }> = [
  { value: 'discount', label: 'Biggest discount' },
  { value: 'name', label: 'Name A–Z' },
  { value: 'price_asc', label: 'Price: low to high' },
  { value: 'price_desc', label: 'Price: high to low' },
  { value: 'demand', label: 'Demand score' },
  { value: 'stock', label: 'Stock: high to low' },
  { value: 'buyback', label: 'Biggest buyback' },
]

export const VAULT_DISCOUNT_OPTIONS: Array<{ value: string; label: string }> = [
  { value: '', label: 'Any discount' },
  { value: '500', label: 'Discount ≥ 5%' },
  { value: '1000', label: 'Discount ≥ 10%' },
  { value: '2000', label: 'Discount ≥ 20%' },
  { value: '3000', label: 'Discount ≥ 30%' },
  { value: '4000', label: 'Discount ≥ 40%' },
  { value: '5000', label: 'Discount ≥ 50%' },
]

export const DEFAULT_VAULT_FILTERS: VaultFilters = {
  search: '',
  category: '',
  rarity: '',
  collection: '',
  wear: '',
  edition: '',
  priceMinCents: '',
  priceMaxCents: '',
  minDiscountBps: '',
  onlySale: false,
  inStock: false,
  intakeState: '',
  campaign: '',
  sort: 'discount',
  page: 1,
  view: 'grid',
  perPage: 24,
}

const SORT_VALUES = new Set<string>(VAULT_SORTS.map((option) => option.value))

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

export function parseVaultFilters(input: string | URLSearchParams): VaultFilters {
  const params = typeof input === 'string' ? new URLSearchParams(input) : input
  const get = (key: string) => params.get(key)?.trim() ?? ''
  const sortRaw = get('sort')
  const sort = SORT_VALUES.has(sortRaw) ? (sortRaw as VaultSort) : DEFAULT_VAULT_FILTERS.sort
  const pageRaw = Number.parseInt(get('page') || '1', 10)
  const perPageRaw = Number.parseInt(get('per_page') || '24', 10)
  const view: VaultView = get('view') === 'list' ? 'list' : 'grid'
  const intakeRaw = get('intake_state')
  const intakeState = ['open', 'limited', 'full', 'reopening'].includes(intakeRaw)
    ? intakeRaw
    : ''
  const promoOnly = ['1', 'true'].includes(get('promo_only'))
  return {
    search: get('search'),
    category: get('category'),
    rarity: get('rarity'),
    collection: get('collection'),
    wear: get('wear'),
    edition: get('edition'),
    priceMinCents: parseNonNegativeInt(get('price_min_cents')),
    priceMaxCents: parseNonNegativeInt(get('price_max_cents')),
    minDiscountBps: parseNonNegativeInt(get('min_discount_bps')),
    onlySale: promoOnly || ['1', 'true'].includes(get('only_sale')),
    inStock: ['1', 'true'].includes(get('in_stock')),
    intakeState,
    campaign: get('campaign'),
    sort,
    page: Number.isFinite(pageRaw) && pageRaw > 0 ? pageRaw : 1,
    view,
    perPage: Number.isFinite(perPageRaw) && perPageRaw >= 1 ? Math.min(100, perPageRaw) : 24,
  }
}

export function vaultFiltersToSearch(filters: VaultFilters): URLSearchParams {
  const params = new URLSearchParams()
  if (filters.search.trim()) params.set('search', filters.search.trim())
  if (filters.category) params.set('category', filters.category)
  if (filters.rarity) params.set('rarity', filters.rarity)
  if (filters.collection) params.set('collection', filters.collection)
  if (filters.wear) params.set('wear', filters.wear)
  if (filters.edition) params.set('edition', filters.edition)
  if (filters.priceMinCents) params.set('price_min_cents', filters.priceMinCents)
  if (filters.priceMaxCents) params.set('price_max_cents', filters.priceMaxCents)
  if (filters.minDiscountBps) params.set('min_discount_bps', filters.minDiscountBps)
  if (filters.onlySale) params.set('only_sale', '1')
  if (filters.inStock) params.set('in_stock', '1')
  if (filters.intakeState) params.set('intake_state', filters.intakeState)
  if (filters.campaign) params.set('campaign', filters.campaign)
  if (filters.sort !== DEFAULT_VAULT_FILTERS.sort) params.set('sort', filters.sort)
  if (filters.page > 1) params.set('page', String(filters.page))
  if (filters.view !== DEFAULT_VAULT_FILTERS.view) params.set('view', filters.view)
  if (filters.perPage !== DEFAULT_VAULT_FILTERS.perPage) {
    params.set('per_page', String(filters.perPage))
  }
  return params
}

export function vaultFiltersToApiParams(filters: VaultFilters): VaultItemsParams {
  const params: VaultItemsParams = {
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
  if (filters.onlySale) params.only_sale = true
  if (filters.inStock) params.in_stock = true
  if (filters.intakeState) params.intake_state = filters.intakeState
  return params
}

export function activeVaultFilterCount(filters: VaultFilters): number {
  let count = 0
  if (filters.search.trim()) count += 1
  if (filters.category) count += 1
  if (filters.rarity) count += 1
  if (filters.collection) count += 1
  if (filters.wear) count += 1
  if (filters.edition) count += 1
  if (filters.priceMinCents) count += 1
  if (filters.priceMaxCents) count += 1
  if (filters.minDiscountBps) count += 1
  if (filters.onlySale) count += 1
  if (filters.inStock) count += 1
  if (filters.intakeState) count += 1
  if (filters.campaign) count += 1
  return count
}

/**
 * Applies a campaign CTA filter on top of URL filter state. Campaign links
 * carry `/vault?campaign=...&promo_only=true`; `promo_only` is translated to
 * the API's `only_sale` plus the filter metadata from `/api/vault/campaigns`.
 */
export function applyCampaignFilter(
  filters: VaultFilters,
  filter:
    | {
        categories?: string[]
        category?: string | null
        collection?: string | null
        promo_only?: boolean
        max_price_cents?: number | null
        sort?: string
      }
    | null
    | undefined,
): VaultFilters {
  if (!filter) {
    return filters
  }
  const categories = filter.categories ?? []
  const category =
    filters.category ||
    filter.category ||
    (categories.length === 1 ? categories[0] : '')
  const collection = filters.collection || filter.collection || ''
  const priceMaxCents =
    filters.priceMaxCents ||
    (filter.max_price_cents != null ? String(filter.max_price_cents) : '')
  const sort =
    filters.sort !== DEFAULT_VAULT_FILTERS.sort
      ? filters.sort
      : filter.sort && SORT_VALUES.has(filter.sort)
        ? (filter.sort as VaultSort)
        : filters.sort
  const onlySale = filters.onlySale || Boolean(filter.promo_only)
  if (
    category === filters.category &&
    collection === filters.collection &&
    priceMaxCents === filters.priceMaxCents &&
    sort === filters.sort &&
    onlySale === filters.onlySale
  ) {
    return filters
  }
  return {
    ...filters,
    category,
    collection,
    priceMaxCents,
    sort,
    onlySale,
  }
}
