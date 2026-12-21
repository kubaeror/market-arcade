/** Wanted Board criteria formatting and lifecycle display helpers. */

import type { WantedAdView, WantedCriteria } from '../api/types'
import { editionLabel, wearLabel } from './catalogFacets'
import { formatFloatMicro } from './format'
import { prettySkuName } from './skuDisplay'

const FEATURE_CHIPS: Array<keyof WantedCriteria> = [
  'certified_only',
  'featured_only',
  'crafted_only',
]

/** Turns Wanted criteria into concise chip labels for cards and modals. */
export function formatWantedCriteria(criteria: WantedCriteria): string[] {
  const chips: string[] = []
  if (criteria.sku) {
    chips.push(`SKU: ${prettySkuName(criteria.sku)}`)
  } else if (criteria.base_id) {
    chips.push(`Base: ${prettySkuName(criteria.base_id)}`)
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
    chips.push(`Pattern: ${criteria.pattern_tier}`)
  }
  if (criteria.min_stickers != null && criteria.min_stickers > 0) {
    chips.push(`≥ ${criteria.min_stickers} sticker${criteria.min_stickers === 1 ? '' : 's'}`)
  }
  if (criteria.required_sticker_sku) {
    chips.push(`Sticker: ${prettySkuName(criteria.required_sticker_sku)}`)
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
      return status
  }
}

export function wantedStatusTone(status: string): 'profit' | 'cyan' | 'neutral' | 'outline' | 'loss' {
  switch (status) {
    case 'open':
      return 'cyan'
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

export function wantedPosterLabel(ad: Pick<WantedAdView, 'poster_kind' | 'poster_id' | 'poster_profile_id'>): string {
  if (ad.poster_profile_id) {
    return `Profile ${ad.poster_profile_id}`
  }
  if (ad.poster_kind === 'contact') {
    return ad.poster_id.replace(/^contact_/, '').replace(/_/g, ' ')
  }
  if (ad.poster_kind === 'bot') {
    return 'Firm desk'
  }
  return ad.poster_id
}

export function wantedMatchesLabel(ad: Pick<WantedAdView, 'match_units' | 'remaining'>): string {
  if (ad.match_units <= 0) {
    return 'No matching items in your inventory'
  }
  const usable = Math.min(ad.match_units, ad.remaining)
  return `You can fulfill ${usable} unit${usable === 1 ? '' : 's'} now`
}
