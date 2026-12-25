/** Container Bay helpers: stack aggregation, key/cap bounds and requests. */

import type { ContainerOpenRequest, ContainerOutcome, InventoryItem } from '../api/types'
import { humanizeKey } from './format'
import { isLockedOnAnyPlatform } from './locks'
import { clampCartQty } from './vaultCart'

/** Fallback stepper ceiling until the server preview returns `max_bulk_open`/`max_opens` (which are authoritative). */
export const DEFAULT_MAX_BULK_OPEN = 500

export interface ContainerTile {
  sku: string
  containerId: string
  name: string
  image: string
  rarity: string
  rarityName: string
  rarityColor: string
  categoryName: string
  containerType: string
  requiresKey: boolean
  keySku: string | null
  keyName?: string | null
  /** Total owned containers across all stack rows/lockers. */
  qty: number
  /** Matching keys currently owned (from server inventory summary). */
  keysOwned: number
  /** Maximum openable bounded by containers and keys. */
  opensAvailable: number
  evPerOpenCents: number | null
  unitValueCents: number
  locked: boolean
  stackIds: string[]
}

export function containerPossibleOpens(
  containerQty: number,
  keysOwned: number,
  requiresKey: boolean,
): number {
  const containers = Math.max(0, Math.floor(containerQty))
  if (!requiresKey) {
    return containers
  }
  return Math.min(containers, Math.max(0, Math.floor(keysOwned)))
}

export function containerOpenMax(
  containerQty: number,
  keysOwned: number,
  requiresKey: boolean,
  maxBulk: number = DEFAULT_MAX_BULK_OPEN,
): number {
  const possible = containerPossibleOpens(containerQty, keysOwned, requiresKey)
  const bulk = Math.max(1, Math.floor(maxBulk))
  return Math.min(possible, bulk)
}

export function clampContainerOpenQty(qty: number, max: number): number {
  if (max <= 0) {
    return 0
  }
  return clampCartQty(qty, 1, max)
}

export type ContainerOpenMode = 'one' | 'n' | 'all' | 'keyless'

export function buildContainerOpenRequest(
  sku: string,
  mode: ContainerOpenMode,
  qty = 1,
  maxOpens = 1,
): ContainerOpenRequest {
  if (mode === 'all' || mode === 'keyless') {
    return { sku, qty: null, all_possible: true }
  }
  const bounded = clampContainerOpenQty(qty, Math.max(1, maxOpens))
  return { sku, qty: mode === 'one' ? 1 : bounded, all_possible: false }
}

export function containerTileFromStacks(entries: InventoryItem[]): ContainerTile[] {
  const bySku = new Map<string, ContainerTile>()
  for (const entry of entries) {
    if (entry.kind !== 'stack' || !entry.is_container) {
      continue
    }
    const requiresKey = Boolean(entry.container_key_sku)
    const keysOwned = entry.container_keys_owned ?? 0
    const existing = bySku.get(entry.sku)
    if (existing) {
      existing.qty += entry.qty
      existing.stackIds.push(entry.id)
      existing.locked = existing.locked && isLockedOnAnyPlatform(entry)
      existing.keysOwned = Math.max(existing.keysOwned, keysOwned)
      existing.opensAvailable = containerPossibleOpens(existing.qty, existing.keysOwned, existing.requiresKey)
    } else {
      bySku.set(entry.sku, {
        sku: entry.sku,
        containerId: entry.base_id,
        name: entry.name,
        image: entry.image,
        rarity: entry.rarity,
        rarityName: entry.rarity_name,
        rarityColor: entry.rarity_color,
        categoryName: entry.category_name,
        containerType: entry.container_type ?? 'container',
        requiresKey,
        keySku: entry.container_key_sku ?? null,
        keyName: entry.container_key_name ?? null,
        qty: entry.qty,
        keysOwned,
        opensAvailable: containerPossibleOpens(entry.qty, keysOwned, requiresKey),
        evPerOpenCents: entry.container_ev_per_open_cents ?? null,
        unitValueCents: entry.unit_value_cents,
        locked: isLockedOnAnyPlatform(entry),
        stackIds: [entry.id],
      })
    }
  }
  return [...bySku.values()]
}

export const CONTAINER_TYPE_LABELS: Record<string, string> = {
  case: 'Weapon Cases',
  sticker_capsule: 'Sticker Capsules',
  autograph_capsule: 'Autograph Capsules',
  souvenir_package: 'Souvenir Packages',
  souvenir_highlight: 'Souvenir Highlight Packages',
  pins_capsule: 'Collectible Pins Capsules',
  patch_capsule: 'Patch Capsules',
  music_kit_box: 'Music Kit Boxes',
  graffiti_box: 'Graffiti Boxes',
  container: 'Other Containers',
}

export function containerTypeLabel(kind: string): string {
  return CONTAINER_TYPE_LABELS[kind] ?? `${humanizeKey(kind)} containers`
}

export type ContainerSort = 'opens_desc' | 'qty_desc' | 'ev_desc' | 'name_asc'

export const CONTAINER_SORTS: Array<{ value: ContainerSort; label: string }> = [
  { value: 'opens_desc', label: 'Openable now' },
  { value: 'qty_desc', label: 'Quantity' },
  { value: 'ev_desc', label: 'EV per open' },
  { value: 'name_asc', label: 'Name A–Z' },
]

export function sortContainerTiles(tiles: ContainerTile[], sort: ContainerSort): ContainerTile[] {
  const sorted = [...tiles]
  switch (sort) {
    case 'qty_desc':
      sorted.sort((a, b) => b.qty - a.qty || a.name.localeCompare(b.name))
      break
    case 'ev_desc':
      sorted.sort(
        (a, b) =>
          (b.evPerOpenCents ?? 0) - (a.evPerOpenCents ?? 0) || a.name.localeCompare(b.name),
      )
      break
    case 'name_asc':
      sorted.sort((a, b) => a.name.localeCompare(b.name))
      break
    default:
      sorted.sort((a, b) => b.opensAvailable - a.opensAvailable || a.name.localeCompare(b.name))
  }
  return sorted
}

export function groupContainerTiles(tiles: ContainerTile[]): Array<{
  kind: string
  label: string
  tiles: ContainerTile[]
}> {
  const order = [
    'case',
    'sticker_capsule',
    'autograph_capsule',
    'souvenir_package',
    'souvenir_highlight',
    'pins_capsule',
    'patch_capsule',
    'music_kit_box',
    'graffiti_box',
    'container',
  ]
  const groups = new Map<string, ContainerTile[]>()
  for (const tile of tiles) {
    const list = groups.get(tile.containerType) ?? []
    list.push(tile)
    groups.set(tile.containerType, list)
  }
  const keys = [...groups.keys()].sort((a, b) => {
    const ai = order.indexOf(a)
    const bi = order.indexOf(b)
    return (ai < 0 ? 99 : ai) - (bi < 0 ? 99 : bi) || a.localeCompare(b)
  })
  return keys.map((kind) => ({
    kind,
    label: containerTypeLabel(kind),
    tiles: groups.get(kind) ?? [],
  }))
}

export function isHitOutcome(outcome: ContainerOutcome, hitThresholdCents: number): boolean {
  return outcome.big_pull || outcome.estimated_value_cents >= hitThresholdCents
}
