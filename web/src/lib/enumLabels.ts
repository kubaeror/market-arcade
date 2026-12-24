/** Shared player-facing labels for API enums, tiers and statuses.
 *
 * Centralizes wording so the same value (wear, edition, rarity, pattern tier,
 * lot/bid/order/basket/offer status, venue, resolver kind, checkout reason,
 * certificate tier) is spelled consistently across surfaces. Unknown values
 * fall back to title-cased words, never raw snake_case or machine tokens.
 */

import type { OrderSide } from '../api/types'
import { editionLabel, rarityLabel, wearLabel } from './catalogFacets'
import { humanizeKey } from './format'
import { certificateTierLabel } from './vault'

function words(value: string): string {
  return value.replace(/[_-]+/g, ' ').trim()
}

function titleWords(value: string, stripPrefix?: string): string {
  const body = stripPrefix && value.startsWith(stripPrefix) ? value.slice(stripPrefix.length) : value
  const cleaned = words(body)
  return cleaned ? humanizeKey(cleaned) : 'Unknown'
}

export { editionLabel, rarityLabel, wearLabel, certificateTierLabel }

export const PATTERN_TIER_OPTIONS = [
  { value: 'ruby', label: 'Ruby' },
  { value: 'sapphire', label: 'Sapphire' },
  { value: 'black_pearl', label: 'Black Pearl' },
  { value: 'emerald', label: 'Emerald' },
  { value: 'blue_gem', label: 'Blue Gem' },
  { value: 'fade', label: 'Fade' },
  { value: 'crimson_web', label: 'Crimson Web' },
  { value: 'gold', label: 'Gold' },
] as const

export function patternTierLabel(tier: string | null | undefined): string | null {
  if (!tier) {
    return null
  }
  return PATTERN_TIER_OPTIONS.find((option) => option.value === tier)?.label ?? titleWords(tier)
}

export function editionText(edition: string | null | undefined): string | null {
  return edition ? (editionLabel(edition) ?? titleWords(edition)) : null
}

export function wearText(wear: string | null | undefined): string | null {
  return wear ? (wearLabel(wear) ?? titleWords(wear)) : null
}

export function sideLabel(side: OrderSide | string): string {
  switch (side) {
    case 'buy':
      return 'Buy'
    case 'sell':
      return 'Sell'
    default:
      return titleWords(side)
  }
}

export function intakeStateLabel(state: string | null | undefined): string {
  switch (state) {
    case 'open':
      return 'Open'
    case 'limited':
      return 'Limited'
    case 'full':
      return 'Full'
    case 'reopening':
      return 'Reopening'
    default:
      return state ? titleWords(state) : 'Unknown'
  }
}

export function lotStatusLabel(status: string): string {
  switch (status) {
    case 'live':
      return 'Live'
    case 'settled':
      return 'Settled'
    case 'unsold':
      return 'Unsold'
    case 'cancelled':
      return 'Cancelled'
    default:
      return titleWords(status)
  }
}

export function lotKindLabel(kind: string): string {
  switch (kind) {
    case 'bundle_buy_now':
      return 'Bundle lot'
    case 'collector_auction':
      return 'Collector auction'
    case 'liquidation':
      return 'Liquidation lot'
    default:
      return titleWords(kind)
  }
}

export function lotBidStatusLabel(status: string): string {
  switch (status) {
    case 'active':
      return 'Active'
    case 'outbid':
      return 'Outbid'
    case 'won':
      return 'Won'
    case 'refunded':
      return 'Refunded'
    default:
      return titleWords(status)
  }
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
      return titleWords(status)
  }
}

export function orderStatusLabel(status: string): string {
  switch (status) {
    case 'open':
      return 'Open'
    case 'partially_filled':
    case 'partial':
      return 'Partially filled'
    case 'filled':
      return 'Filled'
    case 'cancelled':
      return 'Cancelled'
    default:
      return titleWords(status)
  }
}

export function orderKindLabel(kind: string): string {
  switch (kind) {
    case 'limit':
      return 'Limit'
    case 'market':
      return 'Market'
    case 'iceberg':
      return 'Iceberg'
    case 'ladder':
      return 'Ladder'
    default:
      return titleWords(kind)
  }
}

export function basketLegStatusLabel(status: string): string {
  switch (status) {
    case 'executed':
      return 'Executed'
    case 'skipped':
      return 'Skipped'
    case 'failed':
      return 'Failed'
    default:
      return titleWords(status)
  }
}

export function basketLegKindLabel(kind: string): string {
  switch (kind) {
    case 'limit':
      return 'Limit order'
    case 'market':
      return 'Market order'
    case 'iceberg':
      return 'Iceberg order'
    case 'ladder':
      return 'Ladder order'
    case 'cancel_order':
      return 'Cancel order'
    case 'cancel_ladder':
      return 'Cancel ladder'
    default:
      return titleWords(kind)
  }
}

export function fulfillmentStatusLabel(status: string): string {
  switch (status) {
    case 'partial':
      return 'Partially filled'
    case 'filled':
      return 'Filled'
    default:
      return titleWords(status)
  }
}

export function resolveKindLabel(kind: string | null | undefined): string {
  switch (kind) {
    case 'category_intake_state':
      return 'Category intake state'
    case 'intake_reopen_before':
      return 'Intake reopening'
    case 'reference_price_above':
      return 'Reference price threshold'
    case 'market_mid_above':
      return 'Market mid threshold'
    case 'event_resolved':
      return 'World event outcome'
    case 'league_rank_top':
      return 'League ranking'
    case 'armory_rotation_contains':
      return 'Armory rotation'
    case 'profile_upper_half':
      return 'Profile ranking'
    case 'regime_equals':
      return 'Market regime'
    case 'world_state':
      return 'World state'
    default:
      return kind ? titleWords(kind) : 'World state'
  }
}

export function difficultyLabel(difficulty: string | null | undefined): string {
  switch (difficulty) {
    case 'casual':
      return 'Casual'
    case 'standard':
      return 'Standard'
    case 'hardcore':
      return 'Hardcore'
    default:
      return difficulty ? titleWords(difficulty) : 'Unknown'
  }
}

const CATEGORY_TEXT: Record<string, string> = {
  cases_capsules: 'Cases & Capsules',
  keys: 'Keys',
  stickers: 'Stickers',
  charms: 'Charms',
  agents: 'Agents',
  music_kits: 'Music Kits',
  pins: 'Pins',
  patches: 'Patches',
  graffiti: 'Graffiti',
  knives: 'Knives',
  gloves: 'Gloves',
  rifles: 'Rifles',
  pistols: 'Pistols',
  smgs: 'SMGs',
  heavy: 'Heavy',
  machineguns: 'Machineguns',
  shotguns: 'Shotguns',
  equipment: 'Equipment',
  collectibles: 'Collectibles',
  containers: 'Containers',
  agents_skin: 'Agents',
}

export function categoryLabel(category: string | null | undefined): string {
  if (!category) {
    return 'Item'
  }
  return CATEGORY_TEXT[category] ?? titleWords(category)
}

const VENUE_TEXT: Record<string, string> = {
  market: 'MARKET',
  vault_retail: 'VAULT',
  vault_buyback: 'BUYBACK',
  exchange: 'EXCHANGE',
  wanted: 'WANTED',
  otc: 'OTC',
  bundle: 'BUNDLE',
  auction: 'AUCTION',
  liquidation: 'LIQUIDATION',
  quiet: 'QUIET',
}

export function venueLabel(venue: string | null | undefined): string {
  if (!venue) {
    return '—'
  }
  return VENUE_TEXT[venue] ?? titleWords(venue).toUpperCase()
}

export function checkoutReasonLabel(reason: string | null | undefined): string {
  switch (reason) {
    case 'instance_unavailable':
      return 'No longer available'
    case 'price_changed':
      return 'Price changed'
    case 'total_changed':
      return 'Order total changed'
    case 'stock_exhausted':
      return 'Stock sold out'
    case 'promo_exhausted':
      return 'Promo cap reached'
    case 'promo_unavailable':
      return 'Promo no longer available'
    case 'out_of_stock':
    case 'stock_unavailable':
      return 'Out of stock'
    default:
      return reason ? titleWords(reason) : 'Unavailable'
  }
}

export function printRoleLabel(role: string | null | undefined): string {
  switch (role) {
    case 'buyer':
      return 'Bought'
    case 'seller':
      return 'Sold'
    default:
      return role ? titleWords(role) : 'Trade'
  }
}
