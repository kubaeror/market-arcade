/** Inventory workspace view state <-> URL query serialization. */

import type { InventoryParams } from '../api/endpoints'
import { INVENTORY_CHIP_IDS, type InventoryChipId } from './inventory'

export type InventoryView = 'grid' | 'list'

export interface InventoryViewFilters {
  groupBy: string
  sort: string
  sortDir: 'asc' | 'desc'
  lockerId: string
  search: string
  category: string
  rarity: string
  collection: string
  wear: string
  edition: string
  floatMinMicro: string
  floatMaxMicro: string
  status: string
  source: string
  kind: string
  hasStickers: boolean
  minValueCents: string
  maxValueCents: string
  chips: InventoryChipId[]
  view: InventoryView
}

export const INVENTORY_GROUPINGS: Array<{ value: string; label: string }> = [
  { value: 'stack', label: 'Stacks & bundles' },
  { value: 'none', label: 'Flat (every entry)' },
  { value: 'base_skin', label: 'Base skin' },
  { value: 'category', label: 'Category' },
  { value: 'rarity', label: 'Rarity' },
  { value: 'collection', label: 'Collection' },
  { value: 'locker', label: 'Locker' },
  { value: 'status', label: 'Lock status' },
  { value: 'source', label: 'Source' },
]

export const INVENTORY_SORTS: Array<{ value: string; label: string }> = [
  { value: 'value', label: 'Stack value' },
  { value: 'unit_fvm', label: 'Unit FVM' },
  { value: 'pnl', label: 'Unrealized P&L' },
  { value: 'qty', label: 'Quantity' },
  { value: 'name', label: 'Name A–Z' },
  { value: 'rarity', label: 'Rarity' },
  { value: 'float', label: 'Float' },
  { value: 'wear', label: 'Wear' },
  { value: 'cost_basis', label: 'Cost basis' },
  { value: 'acquired', label: 'Acquired time' },
  { value: 'unlock_time', label: 'Unlock time' },
  { value: 'collection', label: 'Collection' },
  { value: 'container_opens', label: 'Openable containers' },
  { value: 'ev', label: 'Container EV' },
]

const GROUP_IDS = new Set(INVENTORY_GROUPINGS.map((option) => option.value))
const SORT_IDS = new Set(INVENTORY_SORTS.map((option) => option.value))

export const DEFAULT_INVENTORY_FILTERS: InventoryViewFilters = {
  groupBy: 'stack',
  sort: 'value',
  sortDir: 'desc',
  lockerId: '',
  search: '',
  category: '',
  rarity: '',
  collection: '',
  wear: '',
  edition: '',
  floatMinMicro: '',
  floatMaxMicro: '',
  status: '',
  source: '',
  kind: '',
  hasStickers: false,
  minValueCents: '',
  maxValueCents: '',
  chips: [],
  view: 'grid',
}

function parseIntString(raw: string | null): string {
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

export function parseInventoryFilters(input: string | URLSearchParams): InventoryViewFilters {
  const params = typeof input === 'string' ? new URLSearchParams(input) : input
  const get = (key: string) => params.get(key)?.trim() ?? ''
  const groupRaw = get('group_by')
  const sortRaw = get('sort')
  const chipsRaw = get('chips')
  const chips = chipsRaw
    .split(',')
    .map((chip) => chip.trim())
    .filter((chip): chip is InventoryChipId => INVENTORY_CHIP_IDS.has(chip))
  return {
    groupBy: GROUP_IDS.has(groupRaw) ? groupRaw : DEFAULT_INVENTORY_FILTERS.groupBy,
    sort: SORT_IDS.has(sortRaw) ? sortRaw : DEFAULT_INVENTORY_FILTERS.sort,
    sortDir: get('sort_dir') === 'asc' ? 'asc' : 'desc',
    lockerId: get('locker_id'),
    search: get('search'),
    category: get('category'),
    rarity: get('rarity'),
    collection: get('collection'),
    wear: get('wear'),
    edition: get('edition'),
    floatMinMicro: parseIntString(get('float_min_micro')),
    floatMaxMicro: parseIntString(get('float_max_micro')),
    status: ['available', 'locked', 'listed'].includes(get('status')) ? get('status') : '',
    source: get('source'),
    kind: ['instance', 'stack'].includes(get('kind')) ? get('kind') : '',
    hasStickers: ['1', 'true'].includes(get('has_stickers')),
    minValueCents: parseIntString(get('min_value_cents')),
    maxValueCents: parseIntString(get('max_value_cents')),
    chips,
    view: get('view') === 'list' ? 'list' : 'grid',
  }
}

export function inventoryFiltersToSearch(filters: InventoryViewFilters): URLSearchParams {
  const params = new URLSearchParams()
  if (filters.groupBy !== DEFAULT_INVENTORY_FILTERS.groupBy) params.set('group_by', filters.groupBy)
  if (filters.sort !== DEFAULT_INVENTORY_FILTERS.sort) params.set('sort', filters.sort)
  if (filters.sortDir !== DEFAULT_INVENTORY_FILTERS.sortDir) params.set('sort_dir', filters.sortDir)
  if (filters.lockerId) params.set('locker_id', filters.lockerId)
  if (filters.search.trim()) params.set('search', filters.search.trim())
  if (filters.category) params.set('category', filters.category)
  if (filters.rarity) params.set('rarity', filters.rarity)
  if (filters.collection) params.set('collection', filters.collection)
  if (filters.wear) params.set('wear', filters.wear)
  if (filters.edition) params.set('edition', filters.edition)
  if (filters.floatMinMicro) params.set('float_min_micro', filters.floatMinMicro)
  if (filters.floatMaxMicro) params.set('float_max_micro', filters.floatMaxMicro)
  if (filters.status) params.set('status', filters.status)
  if (filters.source) params.set('source', filters.source)
  if (filters.kind) params.set('kind', filters.kind)
  if (filters.hasStickers) params.set('has_stickers', '1')
  if (filters.minValueCents) params.set('min_value_cents', filters.minValueCents)
  if (filters.maxValueCents) params.set('max_value_cents', filters.maxValueCents)
  if (filters.chips.length > 0) params.set('chips', filters.chips.join(','))
  if (filters.view !== DEFAULT_INVENTORY_FILTERS.view) params.set('view', filters.view)
  return params
}

export function inventoryFiltersToApiParams(filters: InventoryViewFilters): InventoryParams {
  const params: InventoryParams = {
    group_by: filters.groupBy,
    sort: filters.sort,
    sort_dir: filters.sortDir,
  }
  if (filters.lockerId) params.locker_id = filters.lockerId
  if (filters.search.trim()) params.search = filters.search.trim()
  if (filters.category) params.category = filters.category
  if (filters.rarity) params.rarity = filters.rarity
  if (filters.collection) params.collection = filters.collection
  if (filters.wear) params.wear = filters.wear
  if (filters.edition) params.edition = filters.edition
  const fmin = Number.parseInt(filters.floatMinMicro, 10)
  const fmax = Number.parseInt(filters.floatMaxMicro, 10)
  if (filters.floatMinMicro !== '' && Number.isFinite(fmin) && fmin >= 0) params.float_min_micro = fmin
  if (filters.floatMaxMicro !== '' && Number.isFinite(fmax) && fmax >= 0) params.float_max_micro = fmax
  if (filters.status) params.status = filters.status
  if (filters.source) params.source = filters.source
  if (filters.kind) params.kind = filters.kind
  if (filters.hasStickers) params.has_stickers = true
  const min = Number.parseInt(filters.minValueCents, 10)
  const max = Number.parseInt(filters.maxValueCents, 10)
  if (filters.minValueCents !== '' && Number.isFinite(min) && min >= 0) {
    params.min_value_cents = min
  }
  if (filters.maxValueCents !== '' && Number.isFinite(max) && max >= 0) {
    params.max_value_cents = max
  }
  return params
}

export function activeInventoryFilterCount(filters: InventoryViewFilters): number {
  let count = 0
  if (filters.lockerId) count += 1
  if (filters.search.trim()) count += 1
  if (filters.category) count += 1
  if (filters.rarity) count += 1
  if (filters.collection) count += 1
  if (filters.wear) count += 1
  if (filters.edition) count += 1
  if (filters.floatMinMicro) count += 1
  if (filters.floatMaxMicro) count += 1
  if (filters.status) count += 1
  if (filters.source) count += 1
  if (filters.kind) count += 1
  if (filters.hasStickers) count += 1
  if (filters.minValueCents) count += 1
  if (filters.maxValueCents) count += 1
  return count + filters.chips.length
}
