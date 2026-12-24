/**
 * Games case browser filter/view state <-> URL query serialization.
 * Server filters use the exact whitelist keys (`family`, `season`,
 * `available`, `rarity`, `pool_type`, `event_tag`, `sort`, `order`);
 * favorites and grid/list view are local URL-only state (never persisted
 * server-side).
 */

import type {
  GameCaseFamily,
  GameCaseQueryParams,
  GameCaseRarity,
  GameCaseSort,
  GameSortOrder,
  PoolType,
} from '../api/games'

export type GameFiltersView = 'grid' | 'list'

export interface GameFilters {
  family: GameCaseFamily | ''
  season: string
  available: '' | 'true' | 'false'
  rarity: GameCaseRarity | ''
  pool_type: PoolType | ''
  event_tag: string
  sort: GameCaseSort
  order: GameSortOrder
  favorites: boolean
  view: GameFiltersView
}

export const DEFAULT_GAME_FILTERS: GameFilters = {
  family: '',
  season: '',
  available: '',
  rarity: '',
  pool_type: '',
  event_tag: '',
  sort: 'rarity',
  order: 'asc',
  favorites: false,
  view: 'grid',
}

export const GAME_FAMILY_OPTIONS: Array<{ value: GameCaseFamily; label: string }> = [
  { value: 'standard', label: 'Standard' },
  { value: 'seasonal', label: 'Seasonal' },
  { value: 'chance_1', label: '1% Chance' },
  { value: 'chance_5', label: '5% Chance' },
  { value: 'chance_10', label: '10% Chance' },
  { value: 'coinflip_50_50', label: '50/50' },
  { value: 'ultra_0_1', label: '0.1% Ultra' },
]

export const GAME_RARITY_OPTIONS: Array<{ value: GameCaseRarity; label: string }> = [
  { value: 'common', label: 'Common' },
  { value: 'uncommon', label: 'Uncommon' },
  { value: 'rare', label: 'Rare' },
  { value: 'epic', label: 'Epic' },
  { value: 'legendary', label: 'Legendary' },
  { value: 'mythic', label: 'Mythic' },
]

export const GAME_POOL_OPTIONS: Array<{ value: PoolType; label: string }> = [
  { value: 'knife_only', label: 'Knife only' },
  { value: 'glove_only', label: 'Glove only' },
  { value: 'sticker_only', label: 'Sticker only' },
  { value: 'agent_only', label: 'Agent only' },
  { value: 'charm_only', label: 'Charm only' },
  { value: 'weapon_only', label: 'Weapon only' },
  { value: 'mixed', label: 'Mixed' },
]

export const GAME_SORT_OPTIONS: Array<{ value: GameCaseSort; label: string }> = [
  { value: 'rarity', label: 'Rarity' },
  { value: 'price', label: 'Price' },
  { value: 'family', label: 'Family' },
  { value: 'name', label: 'Name' },
  { value: 'top_chance', label: 'Top chance' },
  { value: 'season', label: 'Season' },
]

export const GAME_ORDER_OPTIONS: Array<{ value: GameSortOrder; label: string }> = [
  { value: 'asc', label: 'Ascending' },
  { value: 'desc', label: 'Descending' },
]

const FAMILY_VALUES = new Set<string>(GAME_FAMILY_OPTIONS.map((option) => option.value))
const RARITY_VALUES = new Set<string>(GAME_RARITY_OPTIONS.map((option) => option.value))
const POOL_VALUES = new Set<string>(GAME_POOL_OPTIONS.map((option) => option.value))
const SORT_VALUES = new Set<string>(GAME_SORT_OPTIONS.map((option) => option.value))

export function gameFamilyLabel(value: GameCaseFamily | string): string {
  return GAME_FAMILY_OPTIONS.find((option) => option.value === value)?.label ?? value
}

export function gameRarityLabel(value: GameCaseRarity | string): string {
  return GAME_RARITY_OPTIONS.find((option) => option.value === value)?.label ?? value
}

export function gamePoolLabel(value: PoolType | string): string {
  return GAME_POOL_OPTIONS.find((option) => option.value === value)?.label ?? value
}

export function gameUnavailableReasonLabel(
  reason: GameCaseUnavailableReasonLike | null | undefined,
): string {
  if (reason === 'season') {
    return 'Locked · Off-season rotation'
  }
  if (reason === 'event') {
    return 'Locked · Event inactive'
  }
  return ''
}

export type GameCaseUnavailableReasonLike = 'season' | 'event'

function isValidSeason(value: string): boolean {
  return /^[a-z0-9_-]{1,64}$/i.test(value)
}

/** Complete server event-tag (`world_event:<kind>` / `boom:<kind>`). */
export function isValidGameEventTag(value: string): boolean {
  return /^(world_event|boom):[A-Za-z0-9_-]{1,64}$/.test(value)
}

/** Bounded partial draft accepted in URL/local state while typing (only
 * complete tags are sent to the API as `event_tag`). */
export function isGameEventTagDraft(value: string): boolean {
  if (isValidGameEventTag(value)) {
    return true
  }
  if (!value || value.length > 80) {
    return false
  }
  for (const prefix of ['world_event:', 'boom:']) {
    if (prefix.startsWith(value)) {
      return true
    }
    if (value.startsWith(prefix)) {
      const kind = value.slice(prefix.length)
      if (kind.length <= 64 && /^[A-Za-z0-9_-]*$/.test(kind)) {
        return true
      }
    }
  }
  return false
}

/** Parses URL search params; unknown/invalid values fall back to defaults. */
export function parseGameFilters(input: string | URLSearchParams): GameFilters {
  const params = typeof input === 'string' ? new URLSearchParams(input) : input
  const get = (key: string) => params.get(key)?.trim() ?? ''
  const family = get('family')
  const rarity = get('rarity')
  const pool = get('pool_type')
  const season = get('season')
  const available = get('available')
  const eventTag = get('event_tag')
  const sort = get('sort')
  const order = get('order')
  const view = get('view')
  return {
    family: FAMILY_VALUES.has(family) ? (family as GameCaseFamily) : '',
    season: isValidSeason(season) ? season : '',
    available: available === 'true' || available === 'false' ? available : '',
    rarity: RARITY_VALUES.has(rarity) ? (rarity as GameCaseRarity) : '',
    pool_type: POOL_VALUES.has(pool) ? (pool as PoolType) : '',
    event_tag: isGameEventTagDraft(eventTag) ? eventTag : '',
    sort: SORT_VALUES.has(sort) ? (sort as GameCaseSort) : DEFAULT_GAME_FILTERS.sort,
    order: order === 'asc' || order === 'desc' ? order : DEFAULT_GAME_FILTERS.order,
    favorites: ['1', 'true'].includes(get('favorites')),
    view: view === 'list' ? 'list' : 'grid',
  }
}

/** Serializes filter state to clean URL params (defaults omitted). */
export function gameFiltersToSearch(filters: GameFilters): URLSearchParams {
  const params = new URLSearchParams()
  if (filters.family) params.set('family', filters.family)
  if (filters.season) params.set('season', filters.season)
  if (filters.available) params.set('available', filters.available)
  if (filters.rarity) params.set('rarity', filters.rarity)
  if (filters.pool_type) params.set('pool_type', filters.pool_type)
  if (filters.event_tag) params.set('event_tag', filters.event_tag)
  if (filters.sort !== DEFAULT_GAME_FILTERS.sort) params.set('sort', filters.sort)
  if (filters.order !== DEFAULT_GAME_FILTERS.order) params.set('order', filters.order)
  if (filters.favorites) params.set('favorites', '1')
  if (filters.view !== DEFAULT_GAME_FILTERS.view) params.set('view', filters.view)
  return params
}

/** Converts local filter state into exact server query params. */
export function gameFiltersToApiParams(filters: GameFilters): GameCaseQueryParams {
  const params: GameCaseQueryParams = {
    sort: filters.sort,
    order: filters.order,
  }
  if (filters.family) params.family = filters.family
  if (filters.season) params.season = filters.season
  if (filters.available === 'true') params.available = true
  if (filters.available === 'false') params.available = false
  if (filters.rarity) params.rarity = filters.rarity
  if (filters.pool_type) params.pool_type = filters.pool_type
  if (isValidGameEventTag(filters.event_tag)) params.event_tag = filters.event_tag
  return params
}
