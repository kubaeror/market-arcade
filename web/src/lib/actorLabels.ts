/** Actor / profile / lot display labels.
 *
 * Public feeds expose internal actor ids (`p_0001`, `bot_*`, `contact_*`,
 * `vault_*`). These helpers turn them into human labels (`You`, profile name,
 * firm/contact name, house label, or a safe role fallback) and never return
 * raw ids as primary copy. Raw ids belong in `title` tooltips/secondary refs.
 */

import type { ActorDirectoryEntry, LotView, MarketItemSummary } from '../api/types'
import { formatWorldDate, pluralize } from './format'
import { lotKindLabel } from './enumLabels'
import { namesFromLookup, resolveSkuName, type SkuNameSource } from './itemNames'

const HOUSE_ACTOR_LABELS: Record<string, string> = {
  vault_retail: 'VAULT730 Store',
  vault_buyback: 'VAULT730 Buyback',
  vault_trade_desk: 'VAULT730 Trade Desk',
  trade_desk: 'VAULT730 Trade Desk',
  vault_treasury: 'VAULT730 Treasury',
  vault_liquidation_desk: 'VAULT730 Liquidation Desk',
  liquidation: 'VAULT730 Liquidation Desk',
  seed: 'VAULT730',
  market_maker: 'Backed Market Maker',
}

export type ActorNameSource = ReadonlyMap<string, string> | Record<string, string>

export interface ActorLabelOptions {
  meId?: string | null
  names?: ActorNameSource
  fallback?: string
}

function lookupName(names: ActorNameSource | undefined, key: string): string | undefined {
  if (!names) {
    return undefined
  }
  if (names instanceof Map) {
    return names.get(key)
  }
  return (names as Record<string, string>)[key]
}

function normalizedActorKeys(id: string): string[] {
  const keys = [id]
  if (id.startsWith('profile_')) {
    keys.push(id.slice('profile_'.length))
  }
  if (id.startsWith('contact_')) {
    keys.push(id.slice('contact_'.length))
  } else {
    keys.push(`contact_${id}`)
  }
  if (!id.startsWith('profile_')) {
    keys.push(`profile_${id}`)
  }
  return [...new Set(keys)]
}

function fallbackActorLabel(id: string): string {
  if (id.startsWith('bot_') || id.startsWith('firm_')) {
    return 'Firm desk'
  }
  if (id.startsWith('contact_')) {
    return 'Contact'
  }
  if (id.startsWith('vault_') || id.startsWith('house_') || id === 'trade_desk') {
    return 'VAULT730'
  }
  return 'Trader'
}

/** Resolves an actor/profile/venue id to a player-facing display name. */
export function actorDisplayName(
  id: string | null | undefined,
  options: ActorLabelOptions = {},
): string {
  const raw = id?.trim()
  if (!raw) {
    return options.fallback ?? '—'
  }
  const { meId, names } = options
  if (meId && (raw === meId || raw === `profile_${meId}`)) {
    return 'You'
  }
  for (const key of normalizedActorKeys(raw)) {
    const name = lookupName(names, key)
    if (name && name.trim()) {
      return name.trim()
    }
  }
  const house = HOUSE_ACTOR_LABELS[raw]
  if (house) {
    return house
  }
  if (raw.startsWith('liquidation:')) {
    const inner = raw.slice('liquidation:'.length)
    const resolved = actorDisplayName(inner, options)
    return resolved === 'Trader' || resolved === 'Firm desk' ? 'Liquidation desk' : resolved
  }
  return options.fallback ?? fallbackActorLabel(raw)
}

/** Resolves a local profile id to a display name (`You` for the viewer). */
export function profileDisplayName(
  profileId: string | null | undefined,
  options: ActorLabelOptions = {},
): string {
  return actorDisplayName(profileId, { ...options, fallback: options.fallback ?? 'Trader' })
}

/** Builds an actor→name lookup (with profile/contact aliases) from `/api/actors`. */
export function buildActorNameMap(
  entries: ActorDirectoryEntry[] | null | undefined,
): Map<string, string> {
  const map = new Map<string, string>()
  for (const entry of entries ?? []) {
    const id = entry.id.trim()
    const name = entry.name.trim()
    if (!id || !name) {
      continue
    }
    for (const key of normalizedActorKeys(id)) {
      if (!map.has(key)) {
        map.set(key, name)
      }
    }
  }
  return map
}

/** Compact secondary reference for an entity id (`xoff_000007` → `#000007`). */
export function shortRef(id: string | null | undefined): string {
  const raw = id?.trim()
  if (!raw) {
    return '—'
  }
  if (raw.startsWith('#')) {
    return raw
  }
  const separator = raw.indexOf('_')
  const after = separator >= 0 ? raw.slice(separator + 1) : raw
  const compact = after.replace(/[^A-Za-z0-9]/g, '')
  if (!compact) {
    return '—'
  }
  return `#${compact.length > 10 ? compact.slice(0, 8) : compact}`
}

export type LotTitleInput = Pick<LotView, 'kind' | 'title' | 'id'> & {
  items?: Array<{ sku: string; qty?: number; fvm_cents?: number }>
  item_count?: number
  created_at_ms?: number
}

export interface LotTitleOptions {
  names?: SkuNameSource
  lookup?: ReadonlyMap<string, MarketItemSummary>
}

function lotNameSource(
  options: SkuNameSource | LotTitleOptions | undefined,
): SkuNameSource {
  if (!options) {
    return undefined
  }
  if (options instanceof Map || typeof options === 'function') {
    return options
  }
  const raw = options as Record<string, unknown>
  if ('lookup' in raw || 'names' in raw) {
    const lotOptions = options as LotTitleOptions
    if (lotOptions.names) {
      return lotOptions.names
    }
    return lotOptions.lookup ? namesFromLookup(lotOptions.lookup) : undefined
  }
  return options as Record<string, string>
}

/** Human title for a Lot House lot; never falls back to the raw lot id. */
export function lotTitle(
  lot: LotTitleInput,
  names?: SkuNameSource | LotTitleOptions,
): string {
  const explicit = lot.title?.trim()
  if (explicit && explicit !== lot.id) {
    return explicit
  }
  const source = lotNameSource(names)
  const kind = lotKindLabel(lot.kind)
  const items = lot.items ?? []
  const top = [...items].sort((a, b) => (b.fvm_cents ?? 0) - (a.fvm_cents ?? 0))[0]
  const count = lot.item_count ?? items.length
  if (lot.kind === 'bundle_buy_now') {
    if (top) {
      const name = resolveSkuName(top.sku, source)
      if (count > 1) {
        return `${name} bundle`
      }
      return name
    }
    return kind
  }
  if (lot.kind === 'collector_auction') {
    return count > 0 ? `${kind} · ${pluralize(count, 'position')}` : kind
  }
  if (lot.kind === 'liquidation') {
    const date = lot.created_at_ms != null ? formatWorldDate(lot.created_at_ms) : null
    return date ? `${kind} · ${date}` : kind
  }
  if (top) {
    return `${resolveSkuName(top.sku, source)} · ${kind}`
  }
  return kind
}

export function isProfileActor(id: string | null | undefined): boolean {
  const raw = id?.trim() ?? ''
  return raw.startsWith('p_') || raw.startsWith('profile_')
}
