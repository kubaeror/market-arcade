/**
 * Inventory presentation helpers: chips, trade-up eligibility, bundle tiles
 * and locker-move payload construction. All economy values come from the
 * server; these helpers only shape selection and display.
 */

import type { InventoryItem, MoveInventoryRequest } from '../api/types'
import { groupBySku, selectGroupSubset, type ItemGroup } from './grouping'
import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedOnAnyPlatform,
  lockStatusLabel,
} from './locks'
import { isItemTradable } from './tradability'

export type InventoryChipId =
  | 'cases_capsules'
  | 'keys'
  | 'stickers'
  | 'charms'
  | 'agents'
  | 'music_kits'
  | 'pins'
  | 'patches'
  | 'graffiti'
  | 'trade_up_eligible'
  | 'locked'
  | 'listed'
  | 'sell_candidates'
  | 'underwater'
  | 'duplicates'
  | 'high_value'
  | 'craft_inputs'

export interface InventoryChipDef {
  id: InventoryChipId
  label: string
  title: string
}

export const INVENTORY_CHIPS: InventoryChipDef[] = [
  {
    id: 'cases_capsules',
    label: 'Cases & Capsules',
    title: 'Containers and capsules (category: Cases & Capsules)',
  },
  { id: 'keys', label: 'Keys', title: 'Keys (category: Keys)' },
  { id: 'stickers', label: 'Stickers', title: 'Stickers (category: Stickers)' },
  { id: 'charms', label: 'Charms', title: 'Charms (category: Charms)' },
  { id: 'agents', label: 'Agents', title: 'Agents (category: Agents)' },
  { id: 'music_kits', label: 'Music Kits', title: 'Music Kits (category: Music Kits)' },
  { id: 'pins', label: 'Pins', title: 'Pins (category: Pins)' },
  { id: 'patches', label: 'Patches', title: 'Patches (category: Patches)' },
  { id: 'graffiti', label: 'Graffiti', title: 'Graffiti (category: Graffiti)' },
  {
    id: 'trade_up_eligible',
    label: 'Trade-up eligible',
    title: 'Unlocked unique weapon skins with a valid trade-up rarity',
  },
  { id: 'locked', label: 'Locked', title: 'Items with an active trade lock on Market or Vault/Trade' },
  { id: 'listed', label: 'Listed', title: 'Items escrowed in an open order' },
  {
    id: 'sell_candidates',
    label: 'Sell candidates',
    title: 'Available items currently valued above their cost basis (unrealized P/L > 0)',
  },
  { id: 'underwater', label: 'Underwater', title: 'Items below cost basis (unrealized P/L < 0)' },
  {
    id: 'duplicates',
    label: 'Duplicates',
    title: 'Stacks with quantity > 1 or multiple entries of the same SKU',
  },
  {
    id: 'high_value',
    label: 'High value',
    title: 'Unit FVM of at least $50.00',
  },
  {
    id: 'craft_inputs',
    label: 'Craft inputs',
    title: 'Unlocked sticker stacks available for sticker craft',
  },
]

export const INVENTORY_CHIP_IDS = new Set<string>(INVENTORY_CHIPS.map((chip) => chip.id))

export const HIGH_VALUE_THRESHOLD_CENTS = 5_000

export const TRADE_UP_STANDARD_RARITIES = new Set([
  'rarity_common_weapon',
  'rarity_uncommon_weapon',
  'rarity_rare_weapon',
  'rarity_mythical_weapon',
  'rarity_legendary_weapon',
])

export const TRADE_UP_COVERT_RARITIES = new Set(['rarity_ancient_weapon'])

export const TRADE_UP_STANDARD_INPUTS = 10
export const TRADE_UP_COVERT_INPUTS = 5

export type TradeUpMode = 'standard' | 'covert'

export function tradeUpModeForRarity(rarity: string | null | undefined): TradeUpMode | null {
  if (!rarity) {
    return null
  }
  if (TRADE_UP_STANDARD_RARITIES.has(rarity)) {
    return 'standard'
  }
  if (TRADE_UP_COVERT_RARITIES.has(rarity)) {
    return 'covert'
  }
  return null
}

export function tradeUpSlotCount(mode: TradeUpMode): number {
  return mode === 'covert' ? TRADE_UP_COVERT_INPUTS : TRADE_UP_STANDARD_INPUTS
}

export function isTradeUpEligible(item: InventoryItem): boolean {
  return (
    isItemTradable(item) &&
    item.kind === 'instance' &&
    isAvailableForNonMarket(item) &&
    item.edition !== 'souvenir' &&
    item.category !== 'knives' &&
    item.category !== 'gloves' &&
    tradeUpModeForRarity(item.rarity) != null
  )
}

export function statTrakOf(item: InventoryItem): boolean {
  return item.edition === 'stattrak'
}

export function candidateMatchesMode(item: InventoryItem, mode: TradeUpMode): boolean {
  if (!isTradeUpEligible(item)) {
    return false
  }
  return tradeUpModeForRarity(item.rarity) === mode
}

export function isSellCandidate(item: InventoryItem): boolean {
  return isItemTradable(item) && isAvailableForNonMarket(item) && item.pnl_cents > 0
}

export function isUnderwater(item: InventoryItem): boolean {
  return item.pnl_cents < 0
}

export function isCraftInput(item: InventoryItem): boolean {
  return (
    item.category === 'stickers' &&
    item.kind === 'stack' &&
    isAvailableForNonMarket(item)
  )
}

function duplicateSkuCounts(items: InventoryItem[]): Map<string, number> {
  const counts = new Map<string, number>()
  for (const item of items) {
    counts.set(item.sku, (counts.get(item.sku) ?? 0) + 1)
  }
  return counts
}

export function itemMatchesChip(
  item: InventoryItem,
  chip: InventoryChipId,
  duplicateCounts: Map<string, number>,
): boolean {
  switch (chip) {
    case 'cases_capsules':
      return item.category === 'cases_capsules'
    case 'keys':
      return item.category === 'keys'
    case 'stickers':
      return item.category === 'stickers'
    case 'charms':
      return item.category === 'charms'
    case 'agents':
      return item.category === 'agents'
    case 'music_kits':
      return item.category === 'music_kits'
    case 'pins':
      return item.category === 'pins'
    case 'patches':
      return item.category === 'patches'
    case 'graffiti':
      return item.category === 'graffiti'
    case 'trade_up_eligible':
      return isTradeUpEligible(item)
    case 'locked':
      return isLockedOnAnyPlatform(item) || item.status === 'locked'
    case 'listed':
      return isListedOrEscrowed(item)
    case 'sell_candidates':
      return isSellCandidate(item)
    case 'underwater':
      return isUnderwater(item)
    case 'duplicates':
      return (
        (item.kind === 'stack' && item.qty > 1) ||
        (duplicateCounts.get(item.sku) ?? 0) > 1
      )
    case 'high_value':
      return item.unit_value_cents >= HIGH_VALUE_THRESHOLD_CENTS
    case 'craft_inputs':
      return isCraftInput(item)
    default:
      return true
  }
}

/** Applies client-side presentation chips (AND semantics) over server entries. */
export function applyInventoryChips(
  items: InventoryItem[],
  chips: InventoryChipId[],
): InventoryItem[] {
  if (chips.length === 0) {
    return items
  }
  const counts = duplicateSkuCounts(items)
  return items.filter((item) => chips.every((chip) => itemMatchesChip(item, chip, counts)))
}

export function summarizeInventory(items: InventoryItem[]): {
  totalValueCents: number
  totalPnlCents: number
  instanceCount: number
  stackCount: number
  totalUnits: number
  lockedCount: number
  listedCount: number
} {
  let totalValueCents = 0
  let totalPnlCents = 0
  let instanceCount = 0
  let stackCount = 0
  let totalUnits = 0
  let lockedCount = 0
  let listedCount = 0
  for (const item of items) {
    totalValueCents += item.value_cents
    totalPnlCents += item.pnl_cents
    totalUnits += item.qty
    if (item.kind === 'instance') {
      instanceCount += 1
    } else {
      stackCount += 1
    }
    if (isListedOrEscrowed(item)) {
      listedCount += 1
    } else if (isLockedOnAnyPlatform(item) || item.status === 'locked') {
      lockedCount += 1
    }
  }
  return {
    totalValueCents,
    totalPnlCents,
    instanceCount,
    stackCount,
    totalUnits,
    lockedCount,
    listedCount,
  }
}

// ---------------------------------------------------------------------------
// Tiles (stacks, unique instances and bundles of identical unique SKUs)
// ---------------------------------------------------------------------------

export interface InventoryTile {
  key: string
  kind: 'stack' | 'instance' | 'bundle'
  entries: InventoryItem[]
  qty: number
  valueCents: number
  unitValueCents: number
  minUnitValueCents: number
  maxUnitValueCents: number
  pnlCents: number
}

function tileFromSingle(entry: InventoryItem): InventoryTile {
  const kind = entry.kind === 'stack' ? 'stack' : 'instance'
  return {
    key: `${kind}:${entry.id}`,
    kind,
    entries: [entry],
    qty: entry.qty,
    valueCents: entry.value_cents,
    unitValueCents: entry.unit_value_cents,
    minUnitValueCents: entry.unit_value_cents,
    maxUnitValueCents: entry.unit_value_cents,
    pnlCents: entry.pnl_cents,
  }
}

/** Collapses repeated same-SKU unique instances into one bundle tile. */
function bundleTileFromGroup(group: ItemGroup<InventoryItem>): InventoryTile {
  const entries = group.instances
  const first = entries[0]
  return {
    key: `bundle:${group.sku}`,
    kind: 'bundle',
    entries,
    qty: entries.length,
    valueCents: entries.reduce((sum, entry) => sum + entry.value_cents, 0),
    unitValueCents: first.unit_value_cents,
    minUnitValueCents: entries.reduce(
      (min, entry) => Math.min(min, entry.unit_value_cents),
      first.unit_value_cents,
    ),
    maxUnitValueCents: entries.reduce(
      (max, entry) => Math.max(max, entry.unit_value_cents),
      first.unit_value_cents,
    ),
    pnlCents: entries.reduce((sum, entry) => sum + entry.pnl_cents, 0),
  }
}

/**
 * Collapses entries into tiles. When `flatten` is false, unique instances with
 * the same SKU become a `bundle` tile (`×N`) while each stack row stays its own
 * tile; when true every entry is its own tile. Uses the shared `groupBySku`
 * grouping model so Inventory and every other surface agree on group keys.
 */
export function buildInventoryTiles(entries: InventoryItem[], flatten: boolean): InventoryTile[] {
  if (flatten) {
    return entries.map(tileFromSingle)
  }
  const positions = new Map<InventoryItem, number>()
  entries.forEach((entry, index) => positions.set(entry, index))
  const positioned: Array<{ index: number; tile: InventoryTile }> = []
  for (const group of groupBySku(entries)) {
    if (group.instances.length > 0) {
      const tile =
        group.instances.length === 1
          ? tileFromSingle(group.instances[0])
          : bundleTileFromGroup(group)
      positioned.push({
        index: positions.get(group.instances[0]) ?? Number.MAX_SAFE_INTEGER,
        tile,
      })
    }
    for (const stack of group.stacks) {
      positioned.push({
        index: positions.get(stack) ?? Number.MAX_SAFE_INTEGER,
        tile: tileFromSingle(stack),
      })
    }
  }
  positioned.sort((a, b) => a.index - b.index)
  return positioned.map((entry) => entry.tile)
}

export interface InventorySelectionStack {
  stackId: string
  sku: string
  qty: number
}

export interface InventorySelectionPayload {
  instanceIds: string[]
  stacks: InventorySelectionStack[]
  stackLines: Array<{ sku: string; qty: number }>
}

/**
 * Builds exact instance ids and stack lines for a selected inventory subset,
 * excluding blocked/non-tradable entries via the shared grouping selection
 * rules. Server previews/checkouts stay authoritative.
 */
export function buildInventorySelectionPayload(
  entries: InventoryItem[],
  options: { nowMs?: number } = {},
): InventorySelectionPayload {
  const instanceIds: string[] = []
  const stacks: InventorySelectionStack[] = []
  const stackLines: Array<{ sku: string; qty: number }> = []
  for (const group of groupBySku(entries, options)) {
    const selection = selectGroupSubset(group, group.qty, 'sell', options)
    instanceIds.push(...selection.instanceIds)
    for (const stack of selection.stacks) {
      stacks.push({ stackId: stack.stackId, sku: stack.sku, qty: stack.qty })
    }
    stackLines.push(...selection.stackLines)
  }
  return { instanceIds, stacks, stackLines }
}

/** Maximum inventory entries accepted by one batch move-to-locker request. */
export const MAX_BULK_MOVE_ITEMS = 100

export interface MoveSource {
  kind: string
  id: string
  /** Full quantity available on the source row (stack qty; 1 for instances). */
  availableQty: number
  /** Requested move quantity; omitted moves the entire source row. */
  moveQty?: number | null
}

/**
 * Builds the atomic `POST /api/inventory/move` payload. Partial stacks include
 * an explicit `qty`; whole stacks omit it so the engine moves the entire row.
 */
export function buildMovePayload(
  sources: MoveSource[],
  lockerId: string | null,
): MoveInventoryRequest {
  const instanceIds: string[] = []
  const stacks: Array<{ stack_id: string; qty?: number | null }> = []
  for (const source of sources) {
    if (source.kind === 'instance') {
      instanceIds.push(source.id)
      continue
    }
    const available = Math.max(1, Math.floor(source.availableQty))
    const requested =
      source.moveQty == null || !Number.isFinite(source.moveQty)
        ? available
        : Math.min(available, Math.max(1, Math.round(source.moveQty)))
    if (requested >= available) {
      stacks.push({ stack_id: source.id })
    } else {
      stacks.push({ stack_id: source.id, qty: requested })
    }
  }
  return {
    instance_ids: instanceIds,
    stacks,
    locker_id: lockerId,
  }
}

export const SOURCE_LABELS: Record<string, string> = {
  vault: 'VAULT730',
  market: 'Market',
  container: 'Container',
  trade_up: 'Trade-Up',
  sticker_craft: 'Sticker Craft',
  armory: 'Armory',
  quest_reward: 'Quest reward',
  reward: 'Reward',
  exchange: 'Exchange',
  lot_house: 'Lot House',
  wanted: 'Wanted Board',
  quiet: 'Quiet Desk',
  liquidation: 'Liquidation',
  seed: 'Starting stock',
}

export function sourceLabel(source: string): string {
  return SOURCE_LABELS[source] ?? humanizeIdentifier(source)
}

/** Humanizes a snake_case or kebab identifier for display. */
export function humanizeIdentifier(value: string): string {
  const words = value.replace(/[_-]+/g, ' ').trim()
  return words.length === 0 ? value : words[0].toUpperCase() + words.slice(1)
}

/** Human-readable per-platform lock/listing state used by inventory detail views. */
export function inventoryLockStatusLabel(entry: InventoryItem, worldTimeMs: number): string {
  if (entry.status === 'listed' || entry.escrow_order_id != null) {
    return 'Listed in open order'
  }
  return lockStatusLabel(entry, worldTimeMs) ?? 'Available'
}

/** Unique escrow order ids across a multi-entry selection (one order can hold several instances). */
export function uniqueEscrowOrderIds(
  entries: Array<{ escrow_order_id: string | null }>,
): string[] {
  return [
    ...new Set(
      entries
        .map((entry) => entry.escrow_order_id)
        .filter((id): id is string => Boolean(id)),
    ),
  ]
}
