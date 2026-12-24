/** Wanted Board criteria formatting and lifecycle display helpers. */

import type { WantedAdView, WantedCriteria } from '../api/types'
import { editionLabel, wearLabel } from './catalogFacets'
import { actorDisplayName, type ActorLabelOptions } from './actorLabels'
import { formatFloatMicro, pluralWord } from './format'
import { patternTierLabel } from './enumLabels'
import { skuDisplayName } from './skuDisplay'

const FEATURE_CHIPS: Array<keyof WantedCriteria> = [
  'certified_only',
  'featured_only',
  'crafted_only',
]

/** Turns Wanted criteria into concise chip labels for cards and modals. */
export function formatWantedCriteria(criteria: WantedCriteria): string[] {
  const chips: string[] = []
  if (criteria.sku) {
    chips.push(`SKU: ${skuDisplayName(criteria.sku)}`)
  } else if (criteria.base_id) {
    chips.push(`Base: ${skuDisplayName(criteria.base_id)}`)
  }
  if (criteria.wear) {
    chips.push(`Wear: ${wearLabel(criteria.wear) ?? criteria.wear}`)
  }
  if (criteria.edition) {
    chips.push(`Edition: ${editionLabel(criteria.edition) ?? criteria.edition}`)
  }
  if (criteria.float_min_micro != null || criteria.float_max_micro != null) {
    const min = criteria.float_min_micro != null ? formatFloatMicro(criteria.float_min_micro) : '0.0000'
    const max = criteria.float_max_micro != null ? formatFloatMicro(criteria.float_max_micro) : '1.0000'
    chips.push(`Float: ${min}–${max}`)
  }
  if (criteria.pattern_tier) {
    chips.push(`Pattern: ${patternTierLabel(criteria.pattern_tier) ?? criteria.pattern_tier}`)
  }
  if (criteria.min_stickers != null && criteria.min_stickers > 0) {
    chips.push(`≥ ${criteria.min_stickers} ${pluralWord(criteria.min_stickers, 'sticker')}`)
  }
  if (criteria.required_sticker_sku) {
    chips.push(`Sticker: ${skuDisplayName(criteria.required_sticker_sku)}`)
  }
  for (const key of FEATURE_CHIPS) {
    if (criteria[key]) {
      const label =
        key === 'certified_only'
          ? 'Certified only'
          : key === 'featured_only'
            ? 'Featured only'
            : 'Sticker-crafted'
      chips.push(label)
    }
  }
  if (chips.length === 0) {
    chips.push('Any matching variant')
  }
  return chips
}

export function wantedStatusTone(status: string): 'profit' | 'lavender-dim' | 'neutral' | 'outline' | 'loss' {
  switch (status) {
    case 'open':
      return 'lavender-dim'
    case 'filled':
      return 'profit'
    case 'cancelled':
      return 'loss'
    default:
      return 'outline'
  }
}

export function wantedProgressPct(ad: Pick<WantedAdView, 'quantity' | 'filled_units'>): number {
  if (ad.quantity <= 0) {
    return 0
  }
  return Math.min(100, Math.round((ad.filled_units / ad.quantity) * 100))
}

export function wantedStatusLabel(status: string): string {
  switch (status) {
    case 'open':
      return 'Open'
    case 'filled':
      return 'Filled'
    case 'cancelled':
      return 'Cancelled'
    case 'expired':
      return 'Expired'
    default:
      return status ? status.charAt(0).toUpperCase() + status.slice(1) : 'Unknown'
  }
}

export function wantedKindLabel(kind: string): string {
  switch (kind) {
    case 'profile':
      return 'Local trader'
    case 'contact':
      return 'Contact'
    case 'bot':
      return 'Firm desk'
    default:
      return kind ? kind.charAt(0).toUpperCase() + kind.slice(1) : 'Trader'
  }
}

export function wantedPosterLabel(
  ad: Pick<WantedAdView, 'poster_kind' | 'poster_id' | 'poster_profile_id'>,
  options: ActorLabelOptions = {},
): string {
  if (ad.poster_profile_id) {
    return actorDisplayName(ad.poster_profile_id, {
      ...options,
      fallback: options.fallback ?? 'Trader',
    })
  }
  if (ad.poster_kind === 'bot') {
    return actorDisplayName(ad.poster_id, {
      ...options,
      fallback: options.fallback ?? 'Firm desk',
    })
  }
  return actorDisplayName(ad.poster_id, {
    ...options,
    fallback: options.fallback ?? (ad.poster_kind === 'contact' ? 'Contact' : 'Trader'),
  })
}

export function wantedAdTitle(
  ad: Pick<WantedAdView, 'title' | 'criteria'>,
): string {
  const title = ad.title?.trim()
  if (title) {
    return title
  }
  const target = ad.criteria.sku ?? ad.criteria.base_id
  if (target) {
    return `${skuDisplayName(target)} wanted`
  }
  return 'Wanted ad'
}

export function wantedMatchesLabel(ad: Pick<WantedAdView, 'match_units' | 'remaining'>): string {
  if (ad.match_units <= 0) {
    return 'No matching items in your inventory'
  }
  const usable = Math.min(ad.match_units, ad.remaining)
  return `You can fulfill ${usable} ${pluralWord(usable, 'unit')} now`
}
