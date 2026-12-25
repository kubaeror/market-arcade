/** Shared presentation helpers for deterministic engine float rarity metadata. */

import { formatPercentBps, humanizeKey } from './format'

const BADGE_LABELS: Record<string, string> = {
  min_float: 'Min float',
  top_0_01_pct: 'Top 0.01% of range',
  top_0_1_pct: 'Top 0.1% of range',
  top_1_pct: 'Top 1% of range',
  top_5_pct: 'Top 5% of range',
  top_10_pct: 'Top 10% of range',
}

/** Maps server float badge/tier ids to human labels (unknown ids are humanized). */
export function floatBadgeLabels(badges: readonly string[]): string[] {
  return badges.map((badge) => BADGE_LABELS[badge] ?? humanizeKey(badge))
}

/** Formats a server rare-float tier/title key as a human label. */
export function floatTierLabel(tier: string): string {
  return BADGE_LABELS[tier] ?? humanizeKey(tier)
}

/** Deduplicates reported badges and falls back to the best tier key when an
 * older payload does not carry `float_badges`. */
export function normalizeFloatBadges(
  badges: readonly string[] | null | undefined,
  tier?: string | null,
): string[] {
  const out: string[] = []
  for (const badge of badges ?? []) {
    if (badge && !out.includes(badge)) {
      out.push(badge)
    }
  }
  if (tier && !out.includes(tier)) {
    out.push(tier)
  }
  return out
}

/** Formats the normalized variant-range percentile as a "Top X% of range"
 * label so thresholds are never read as global skin float percentiles. */
export function floatPercentileLabel(percentileBps: number): string {
  const clamped = Number.isFinite(percentileBps)
    ? Math.min(10_000, Math.max(0, percentileBps))
    : 0
  return `Top ${formatPercentBps(clamped, { signed: false, decimals: 2, trim: true })} of range`
}
