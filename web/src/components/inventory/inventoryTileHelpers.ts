import {
  Gift,
  Package,
  Repeat,
  ScrollText,
  Shield,
  Sparkles,
  Store,
  Tag,
  Vault,
} from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import {
  formatCountdown,
  formatFloatMicro,
  humanizeKey,
} from '../../lib/format'
import type { InventoryTile } from '../../lib/inventory'

export const SOURCE_ICONS: Record<string, typeof Store> = {
  market: Store,
  vault: Vault,
  container: Package,
  trade_up: Sparkles,
  sticker_craft: Tag,
  armory: Shield,
  quest_reward: ScrollText,
  reward: Gift,
  exchange: Repeat,
  lot_house: Package,
  wanted: Tag,
  quiet: Shield,
  liquidation: Sparkles,
}

export function lockLabel(entry: InventoryItem, worldTimeMs: number): string | null {
  if (entry.status === 'listed') {
    return 'Listed in order'
  }
  if (entry.locked) {
    if (entry.unlock_at_ms != null && entry.unlock_at_ms > worldTimeMs) {
      return `Locked ${formatCountdown(entry.unlock_at_ms - worldTimeMs)}`
    }
    return 'Locked'
  }
  return null
}

export function tileLockSummary(tile: InventoryTile, worldTimeMs: number): string | null {
  const listed = tile.entries.filter((entry) => entry.status === 'listed').length
  const lockedEntries = tile.entries.filter(
    (entry) => entry.locked && entry.status !== 'listed',
  )
  const parts: string[] = []
  if (listed > 0) {
    parts.push(tile.entries.length > 1 ? `${listed} listed` : 'Listed in order')
  }
  if (lockedEntries.length > 0) {
    const nextUnlock = lockedEntries
      .map((entry) => entry.unlock_at_ms)
      .filter((value): value is number => value != null && value > worldTimeMs)
      .sort((a, b) => a - b)[0]
    const prefix = lockedEntries.length > 1 ? `${lockedEntries.length} locked` : 'Locked'
    parts.push(
      nextUnlock != null ? `${prefix} ${formatCountdown(nextUnlock - worldTimeMs)}` : prefix,
    )
  }
  return parts.length > 0 ? parts.join(' · ') : null
}

export function variantLine(entry: InventoryItem): string {
  if (entry.kind === 'instance') {
    return [
      wearLabel(entry.wear),
      editionLabel(entry.edition),
      entry.float_micro != null ? `float ${formatFloatMicro(entry.float_micro)}` : null,
    ]
      .filter(Boolean)
      .join(' · ')
  }
  return [entry.category_name, entry.item_type ? humanizeKey(entry.item_type) : null]
    .filter(Boolean)
    .join(' · ')
}

