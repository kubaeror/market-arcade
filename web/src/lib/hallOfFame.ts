/** Hall of Fame / Float Museum presentation helpers. Pure display mapping;
 * every ranking, value and float percentile comes from the server. */

import type {
  HallCollectorEntry,
  HallCraftEntry,
  HallFloatEntry,
  HallOfFameResponse,
  HallOwner,
  HallTitle,
} from '../api/types'
import { humanizeKey } from './format'

export { floatBadgeLabels, floatPercentileLabel } from './floatRarity'

/** Market item detail path for a SKU. */
export function marketItemPath(sku: string): string {
  return `/market/${encodeURIComponent(sku)}`
}

/** Public office/profile page path for non-retired profile owners only. */
export function ownerProfilePath(owner: HallOwner): string | null {
  if (owner.kind !== 'profile') {
    return null
  }
  const id = owner.profile_id?.trim()
  if (!id) {
    return null
  }
  return `/office/public/${encodeURIComponent(id)}`
}

/** Public profile page path for a collector entry. */
export function collectorProfilePath(entry: Pick<HallCollectorEntry, 'profile_id'>): string {
  return `/office/public/${encodeURIComponent(entry.profile_id)}`
}

/** Human role/class label for a public owner descriptor. */
export function ownerRoleLabel(owner: HallOwner): string {
  if (owner.kind === 'profile') {
    return 'Trader'
  }
  if (owner.kind === 'bot') {
    return owner.archetype ? `Bot · ${humanizeKey(owner.archetype)}` : 'Bot'
  }
  if (owner.kind === 'venue') {
    if (owner.archetype === 'trade_desk') {
      return 'Venue desk'
    }
    if (owner.archetype === 'contact') {
      return 'Venue partner'
    }
    return 'Venue'
  }
  return 'Owner'
}

/** Avatar initials fallback when a bot/venue does not expose initials. */
export function ownerInitials(owner: HallOwner, fallback: string): string {
  const raw = owner.avatar_initials?.trim()
  if (raw) {
    return raw.slice(0, 3).toUpperCase()
  }
  return fallback
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? '')
    .join('') || '?'
}

/** Combo chips shown on a Top Crafts entry. */
export function craftComboLabels(entry: Pick<HallCraftEntry, 'four_sticker_combo' | 'full_set_bonus'>): string[] {
  const labels: string[] = []
  if (entry.four_sticker_combo) {
    labels.push('4-sticker combo')
  }
  if (entry.full_set_bonus) {
    labels.push('Full-set bonus')
  }
  return labels
}

/** Title labels for a collector card. */
export function collectorTitleNames(titles: readonly HallTitle[]): string[] {
  return titles.map((title) => title.name)
}

/** Total public cards across all three boards. */
export function hallBoardCounts(data: Pick<HallOfFameResponse, 'float_museum' | 'top_crafts' | 'top_collectors'>): {
  float_museum: number
  top_crafts: number
  top_collectors: number
} {
  return {
    float_museum: data.float_museum.length,
    top_crafts: data.top_crafts.length,
    top_collectors: data.top_collectors.length,
  }
}

/** True when every board is empty (the museum still renders stats/privacy copy). */
export function isHallEmpty(
  data: Pick<HallOfFameResponse, 'float_museum' | 'top_crafts' | 'top_collectors'>,
): boolean {
  const counts = hallBoardCounts(data)
  return counts.float_museum === 0 && counts.top_crafts === 0 && counts.top_collectors === 0
}

/** Formats a HallFloatEntry owner display name fallback. */
export function floatOwnerName(entry: Pick<HallFloatEntry, 'owner'>): string {
  return entry.owner.handle
}

/** Formats a collector score for display. */
export function collectorScoreLabel(entry: Pick<HallCollectorEntry, 'collector_score'>): string {
  return entry.collector_score.toLocaleString('en-US')
}

export type HallTab = 'float_museum' | 'top_crafts' | 'top_collectors'

export const HALL_TABS: ReadonlyArray<{ id: HallTab; label: string }> = [
  { id: 'float_museum', label: 'Float Museum' },
  { id: 'top_crafts', label: 'Top Crafts' },
  { id: 'top_collectors', label: 'Top Collectors' },
]
