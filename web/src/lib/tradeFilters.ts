/**
 * CS.MONEY-style Trade page filter state <-> URL query serialization and
 * per-profile saved filter presets. The URL is the source of truth for share,
 * refresh and back/forward; partner is managed separately by TradePage so it
 * survives filter changes.
 */

import type { TradeItemsParams } from '../api/endpoints'
import type { TradeSort } from '../api/types'
import {
  STORAGE_KEYS,
  readStoredRecentTradeSearches,
  readStoredTradeSavedFilters,
  writeStoredRecentTradeSearches,
  writeStoredTradeSavedFilters,
} from './storage'

export interface TradeFilters {
  search: string
  category: string
  categories: string
  wear: string
  edition: string
  rarity: string
  collection: string
  patternTier: string
  priceMinCents: string
  priceMaxCents: string
  minDiscountBps: string
  onlyBelowSteam: boolean
  floatMinMicro: string
  floatMaxMicro: string
  hasStickers: boolean
  minStickers: string
  lock: 'any' | 'instant' | 'locked' | 'ending_soon'
  endingWithinMs: string
  favoritesOnly: boolean
  sort: TradeSort
  page: number
  perPage: number
}

export const TRADE_SORTS: Array<{ value: TradeSort; label: string }> = [
  { value: 'default', label: 'Default sorting' },
  { value: 'below_steam', label: 'Below Steam first (biggest discount)' },
  { value: 'price_to_steam_asc', label: 'Lowest % of Steam price' },
  { value: 'price_asc', label: 'Price: low to high' },
  { value: 'price_desc', label: 'Price: high to low' },
  { value: 'float_asc', label: 'Float: low to high' },
  { value: 'float_desc', label: 'Float: high to low' },
  { value: 'stickers_desc', label: 'Most stickers' },
  { value: 'ending_soon', label: 'Ending soon first' },
]

export const DEFAULT_TRADE_FILTERS: TradeFilters = {
  search: '',
  category: '',
  categories: '',
  wear: '',
  edition: '',
  rarity: '',
  collection: '',
  patternTier: '',
  priceMinCents: '',
  priceMaxCents: '',
  minDiscountBps: '',
  onlyBelowSteam: false,
  floatMinMicro: '',
  floatMaxMicro: '',
  hasStickers: false,
  minStickers: '',
  lock: 'any',
  endingWithinMs: '',
  favoritesOnly: false,
  sort: 'default',
  page: 1,
  perPage: 24,
}

const SORT_VALUES = new Set<string>(TRADE_SORTS.map((option) => option.value))

export const TRADE_FILTER_QUERY_KEYS = [
  'search',
  'category',
  'categories',
  'wear',
  'edition',
  'rarity',
  'collection',
  'pattern_tier',
  'min_price_cents',
  'max_price_cents',
  'min_discount_bps',
  'only_below_steam',
  'below_steam',
  'float_min_micro',
  'float_max_micro',
  'has_stickers',
  'min_stickers',
  'lock',
  'ending_within_ms',
  'favorites_only',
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

/** Parses URL search params into normalized trade filter state. */
export function parseTradeFilters(input: string | URLSearchParams): TradeFilters {
  const params = typeof input === 'string' ? new URLSearchParams(input) : input
  const get = (key: string) => params.get(key)?.trim() ?? ''
  const sortRaw = get('sort')
  const sort = SORT_VALUES.has(sortRaw) ? (sortRaw as TradeSort) : DEFAULT_TRADE_FILTERS.sort
  const pageRaw = Number.parseInt(get('page') || '1', 10)
  const perPageRaw = Number.parseInt(get('per_page') || '24', 10)
  const lockRaw = get('lock').toLowerCase()
  const lock: TradeFilters['lock'] =
    lockRaw === 'instant' || lockRaw === 'locked' || lockRaw === 'ending_soon'
      ? lockRaw
      : 'any'
  return {
    search: get('search'),
    category: get('category'),
    categories: parseCsv(params.get('categories')),
    wear: parseCsv(params.get('wear')),
    edition: parseCsv(params.get('edition')),
    rarity: get('rarity'),
    collection: get('collection'),
    patternTier: get('pattern_tier'),
    priceMinCents: parseNonNegativeInt(get('min_price_cents')),
    priceMaxCents: parseNonNegativeInt(get('max_price_cents')),
    minDiscountBps: parseNonNegativeInt(get('min_discount_bps')),
    onlyBelowSteam: parseBool(get('only_below_steam')) || parseBool(get('below_steam')),
    floatMinMicro: parseNonNegativeInt(get('float_min_micro')),
    floatMaxMicro: parseNonNegativeInt(get('float_max_micro')),
    hasStickers: parseBool(get('has_stickers')),
    minStickers: parseNonNegativeInt(get('min_stickers')),
    lock,
    endingWithinMs:
      lock === 'ending_soon' ? parseNonNegativeInt(get('ending_within_ms')) : '',
    favoritesOnly: parseBool(get('favorites_only')) || parseBool(get('favorites')),
    sort,
    page: Number.isFinite(pageRaw) && pageRaw > 0 ? pageRaw : 1,
    perPage: Number.isFinite(perPageRaw) && perPageRaw >= 1 ? Math.min(60, perPageRaw) : 24,
  }
}

/** Writes filter state into an existing URLSearchParams, preserving `partner`. */
export function writeTradeFiltersToParams(
  existing: URLSearchParams,
  filters: TradeFilters,
): URLSearchParams {
  const params = new URLSearchParams(existing)
  for (const key of TRADE_FILTER_QUERY_KEYS) {
    params.delete(key)
  }
  if (filters.search.trim()) params.set('search', filters.search.trim())
  if (filters.category) params.set('category', filters.category)
  if (filters.categories) params.set('categories', filters.categories)
  if (filters.wear) params.set('wear', filters.wear)
  if (filters.edition) params.set('edition', filters.edition)
  if (filters.rarity) params.set('rarity', filters.rarity)
  if (filters.collection) params.set('collection', filters.collection)
  if (filters.patternTier) params.set('pattern_tier', filters.patternTier)
  if (filters.priceMinCents) params.set('min_price_cents', filters.priceMinCents)
  if (filters.priceMaxCents) params.set('max_price_cents', filters.priceMaxCents)
  if (filters.minDiscountBps) params.set('min_discount_bps', filters.minDiscountBps)
  if (filters.onlyBelowSteam) params.set('only_below_steam', '1')
  if (filters.floatMinMicro) params.set('float_min_micro', filters.floatMinMicro)
  if (filters.floatMaxMicro) params.set('float_max_micro', filters.floatMaxMicro)
  if (filters.hasStickers) params.set('has_stickers', '1')
  if (filters.minStickers) params.set('min_stickers', filters.minStickers)
  if (filters.lock !== DEFAULT_TRADE_FILTERS.lock) params.set('lock', filters.lock)
  if (filters.lock === 'ending_soon' && filters.endingWithinMs) {
    params.set('ending_within_ms', filters.endingWithinMs)
  }
  if (filters.favoritesOnly) params.set('favorites_only', '1')
  if (filters.sort !== DEFAULT_TRADE_FILTERS.sort) params.set('sort', filters.sort)
  if (filters.page > 1) params.set('page', String(filters.page))
  if (filters.perPage !== DEFAULT_TRADE_FILTERS.perPage) {
    params.set('per_page', String(filters.perPage))
  }
  return params
}

/** Converts filter state into the API query parameters for `/api/exchange/trade/items`. */
export function tradeFiltersToApiParams(
  filters: TradeFilters,
  partner: string,
): TradeItemsParams {
  const params: TradeItemsParams = {
    partner,
    sort: filters.sort,
    page: filters.page,
    per_page: filters.perPage,
  }
  if (filters.search.trim()) params.search = filters.search.trim()
  if (filters.category) params.category = filters.category
  if (filters.categories) params.categories = filters.categories
  if (filters.wear) params.wear = filters.wear
  if (filters.edition) params.edition = filters.edition
  if (filters.rarity) params.rarity = filters.rarity
  if (filters.collection) params.collection = filters.collection
  if (filters.patternTier) params.pattern_tier = filters.patternTier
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
  if (filters.onlyBelowSteam) params.only_below_steam = true
  const fmin = Number.parseInt(filters.floatMinMicro, 10)
  const fmax = Number.parseInt(filters.floatMaxMicro, 10)
  if (filters.floatMinMicro !== '' && Number.isFinite(fmin) && fmin >= 0) {
    params.float_min_micro = fmin
  }
  if (filters.floatMaxMicro !== '' && Number.isFinite(fmax) && fmax >= 0) {
    params.float_max_micro = fmax
  }
  if (filters.hasStickers) params.has_stickers = true
  const minStickers = Number.parseInt(filters.minStickers, 10)
  if (filters.minStickers !== '' && Number.isFinite(minStickers) && minStickers > 0) {
    params.min_stickers = minStickers
  }
  if (filters.lock !== 'any') params.lock = filters.lock
  if (filters.lock === 'ending_soon' && filters.endingWithinMs) {
    const ending = Number.parseInt(filters.endingWithinMs, 10)
    if (Number.isFinite(ending) && ending > 0) {
      params.ending_within_ms = ending
    }
  }
  if (filters.favoritesOnly) params.favorites_only = true
  return params
}

/** Counts active filters (excludes sort/page). */
export function activeTradeFilterCount(filters: TradeFilters): number {
  let count = 0
  if (filters.search.trim()) count += 1
  if (filters.category) count += 1
  if (filters.categories) count += 1
  if (filters.wear) count += 1
  if (filters.edition) count += 1
  if (filters.rarity) count += 1
  if (filters.collection) count += 1
  if (filters.patternTier) count += 1
  if (filters.priceMinCents) count += 1
  if (filters.priceMaxCents) count += 1
  if (filters.minDiscountBps) count += 1
  if (filters.onlyBelowSteam) count += 1
  if (filters.floatMinMicro) count += 1
  if (filters.floatMaxMicro) count += 1
  if (filters.hasStickers) count += 1
  if (filters.minStickers) count += 1
  if (filters.lock !== 'any') count += 1
  if (filters.lock === 'ending_soon' && filters.endingWithinMs) count += 1
  if (filters.favoritesOnly) count += 1
  return count
}

export interface SavedTradeFilter {
  id: string
  name: string
  filters: TradeFilters
  createdAt: number
  preset?: boolean
}

function presetFilters(patch: Partial<TradeFilters>): TradeFilters {
  return { ...DEFAULT_TRADE_FILTERS, ...patch, page: 1 }
}

export const DEFAULT_SAVED_TRADE_FILTERS: SavedTradeFilter[] = [
  {
    id: 'preset_under_5',
    name: 'Under $5',
    filters: presetFilters({ priceMaxCents: '500' }),
    createdAt: 0,
    preset: true,
  },
  {
    id: 'preset_knives',
    name: 'Knives',
    filters: presetFilters({ category: 'knives' }),
    createdAt: 0,
    preset: true,
  },
  {
    id: 'preset_below_steam',
    name: 'Below Steam',
    filters: presetFilters({ onlyBelowSteam: true, sort: 'below_steam' }),
    createdAt: 0,
    preset: true,
  },
  {
    id: 'preset_float_010',
    name: 'Float < 0.10',
    filters: presetFilters({ floatMaxMicro: '100000' }),
    createdAt: 0,
    preset: true,
  },
]

export function savedTradeFiltersKey(profileId: string): string {
  return STORAGE_KEYS.tradeSavedFilters(profileId)
}

export function readSavedTradeFilters(profileId: string): SavedTradeFilter[] {
  if (!profileId) {
    return []
  }
  const stored = readStoredTradeSavedFilters<SavedTradeFilter>(profileId)
  if (!Array.isArray(stored)) {
    return []
  }
  return stored
    .filter(
      (entry) =>
        entry &&
        typeof entry.id === 'string' &&
        typeof entry.name === 'string' &&
        entry.filters &&
        typeof entry.filters === 'object',
    )
    .map((entry) => ({ ...entry, filters: { ...DEFAULT_TRADE_FILTERS, ...entry.filters, page: 1 } }))
}

export function writeSavedTradeFilters(profileId: string, items: SavedTradeFilter[]): void {
  if (!profileId) {
    return
  }
  writeStoredTradeSavedFilters(profileId, items)
}

/** Formats a micro float value as a 0.00–1.00 input string. */
export function microToFloatInput(micro: string): string {
  if (!micro) {
    return ''
  }
  const value = Number.parseInt(micro, 10)
  if (!Number.isFinite(value)) {
    return ''
  }
  return (value / 1_000_000).toFixed(4).replace(/0+$/, '').replace(/\.$/, '')
}

/** Parses a 0.00–1.00 input string into clamped micro-units, or null when invalid. */
export function floatInputToMicro(input: string): number | null {
  const cleaned = input.trim()
  if (!cleaned) {
    return null
  }
  const value = Number(cleaned)
  if (!Number.isFinite(value) || value < 0 || value > 1) {
    return null
  }
  return Math.round(value * 1_000_000)
}


export function recentTradeSearchesKey(profileId: string): string {
  return STORAGE_KEYS.tradeRecentSearches(profileId)
}

/** Reads recent Trade searches for one profile (localStorage, max 8, newest first). */
export function readRecentTradeSearches(profileId: string): string[] {
  if (!profileId) {
    return []
  }
  const stored = readStoredRecentTradeSearches<string>(profileId)
  if (!Array.isArray(stored)) {
    return []
  }
  const seen = new Set<string>()
  const out: string[] = []
  for (const raw of stored) {
    if (typeof raw !== 'string') {
      continue
    }
    const value = raw.trim()
    if (!value || seen.has(value.toLowerCase())) {
      continue
    }
    seen.add(value.toLowerCase())
    out.push(value)
    if (out.length >= 8) {
      break
    }
  }
  return out
}

/** Adds one search term to the profile-scoped recent searches list. */
export function addRecentTradeSearch(profileId: string, query: string): string[] {
  const value = query.trim()
  if (!profileId || !value) {
    return readRecentTradeSearches(profileId)
  }
  const existing = readRecentTradeSearches(profileId).filter(
    (entry) => entry.toLowerCase() !== value.toLowerCase(),
  )
  const next = [value, ...existing].slice(0, 8)
  writeStoredRecentTradeSearches(profileId, next)
  return next
}

export function toggleCsv(raw: string, id: string, checked: boolean): string {
  const current = raw ? raw.split(',').filter(Boolean) : []
  const next = checked
    ? current.includes(id)
      ? current
      : [...current, id]
    : current.filter((value) => value !== id)
  return next.join(',')
}

export function csvHas(raw: string, id: string): boolean {
  return raw.split(',').includes(id)
}
