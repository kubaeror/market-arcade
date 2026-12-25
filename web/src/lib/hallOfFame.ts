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
import { floatView } from './floatView'
import { floatPercentileLabel } from './floatRarity'
import { humanizeKey } from './format'

export { floatBadgeLabels, floatPercentileLabel } from './floatRarity'

/** Dedicated 6-decimal Float Museum formatter (`0.060009`, `0.000043`).
 * Shared `formatFloatMicro` stays 4-decimal for the rest of the app. */
export function formatMuseumFloatMicro(micro: number | null | undefined): string {
  if (micro == null || !Number.isFinite(micro)) {
    return '—'
  }
  return (micro / 1_000_000).toFixed(6)
}

/** Short, visible reference for a concrete instance id so duplicate floats
 * from distinct instances stay distinguishable on Float Museum cards. */
export function shortInstanceRef(instanceId: string): string {
  const trimmed = instanceId.trim()
  if (!trimmed) {
    return '—'
  }
  return trimmed.length <= 10 ? trimmed : `…${trimmed.slice(-8)}`
}

export interface MuseumFloatDisplay {
  hasFloat: boolean
  floatLabel: string
  rangeLabel: string
  percentileBps: number | null
  percentileLabel: string | null
  badges: string[]
  tier: string | null
}

export interface MuseumFloatDisplayInput {
  float_micro?: number | null
  min_float_micro?: number | null
  max_float_micro?: number | null
  float_percentile_bps?: number | null
  float_tier?: string | null
  badges?: readonly string[] | null
  floatless?: boolean | null
}

/** Display projection for a Float Museum entry. Reuses the shared floatless
 * helper so floatless/absent-bound rows never render a false `0.000000`,
 * range badge or percentile. */
export function museumFloatDisplay(entry: MuseumFloatDisplayInput): MuseumFloatDisplay {
  const view = floatView({
    floatless: entry.floatless,
    float_micro: entry.float_micro,
    float_percentile_bps: entry.float_percentile_bps,
    float_tier: entry.float_tier,
    float_badges: entry.badges,
  })
  const minFloat = entry.min_float_micro
  const maxFloat = entry.max_float_micro
  const hasBounds =
    minFloat != null &&
    maxFloat != null &&
    Number.isFinite(minFloat) &&
    Number.isFinite(maxFloat)
  const hasFloat = !view.floatless && view.float_micro != null && hasBounds
  if (!hasFloat) {
    return {
      hasFloat: false,
      floatLabel: '—',
      rangeLabel: '—',
      percentileBps: null,
      percentileLabel: null,
      badges: [],
      tier: null,
    }
  }
  return {
    hasFloat: true,
    floatLabel: formatMuseumFloatMicro(view.float_micro),
    rangeLabel: `${formatMuseumFloatMicro(minFloat)} – ${formatMuseumFloatMicro(maxFloat)}`,
    percentileBps: view.float_percentile_bps,
    percentileLabel:
      view.float_percentile_bps != null ? floatPercentileLabel(view.float_percentile_bps) : null,
    badges: view.float_badges,
    tier: view.float_tier,
  }
}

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
