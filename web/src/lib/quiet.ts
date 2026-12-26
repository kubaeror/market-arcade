/** Quiet Desk display helpers: exposure gauge, leak risk and deal state copy. */

import type { QuietDeal } from '../api/types'
import { humanizeKey } from './format'
import { resolveSkuName, type SkuNameSource } from './itemNames'
import { instanceDisplayName } from './skuDisplay'

export function quietArchetypeLabel(archetype: string): string {
  switch (archetype) {
    case 'impatient_fund':
      return 'Impatient fund'
    case 'discreet_collector':
      return 'Discreet collector'
    case 'stealth_accumulator':
      return 'Stealth accumulator'
    case 'liquidity_seeker':
      return 'Liquidity seeker'
    case 'rebalancing_desk':
      return 'Rebalancing desk'
    default:
      return humanizeKey(archetype)
  }
}

export interface ExposureBand {
  label: string
  tone: 'profit' | 'info' | 'lavender' | 'warn' | 'loss'
  description: string
}

export function exposureBand(exposure: number, coolingThreshold = 85): ExposureBand {
  if (exposure >= coolingThreshold) {
    return {
      label: 'Cooling-off',
      tone: 'loss',
      description: 'Cipher pauses new Quiet deals until exposure decays below the resume threshold.',
    }
  }
  if (exposure >= 70) {
    return {
      label: 'Expose risk',
      tone: 'loss',
      description: 'High exposure: a leak can escalate to a named Exposé.',
    }
  }
  if (exposure >= 35) {
    return {
      label: 'Whale watch',
      tone: 'warn',
      description: 'Elevated exposure: leaks may surface as confirmed Whale Watch prints.',
    }
  }
  if (exposure >= 15) {
    return {
      label: 'Guarded',
      tone: 'lavender',
      description: 'Moderate exposure: quiet trades stay anonymous, leaks read as rumors.',
    }
  }
  return {
    label: 'Low profile',
    tone: 'profit',
    description: 'Minimal attention. Quiet trades never print on the public tape.',
  }
}

export interface LeakRisk {
  label: string
  tone: 'profit' | 'info' | 'lavender' | 'warn' | 'loss'
  percentLabel: string
}

export function leakRiskIndicator(leakChanceBps: number): LeakRisk {
  const pct = Math.max(0, leakChanceBps) / 100
  const percentLabel = `${pct.toFixed(pct < 1 ? 2 : 1)}%`
  if (leakChanceBps <= 100) {
    return { label: 'Minimal', tone: 'profit', percentLabel }
  }
  if (leakChanceBps <= 400) {
    return { label: 'Low', tone: 'info', percentLabel }
  }
  if (leakChanceBps <= 1_000) {
    return { label: 'Moderate', tone: 'lavender', percentLabel }
  }
  if (leakChanceBps <= 2_500) {
    return { label: 'Elevated', tone: 'warn', percentLabel }
  }
  return { label: 'Severe', tone: 'loss', percentLabel }
}

export function leakTierLabel(tier: string | null | undefined): string {
  switch (tier) {
    case 'rumor':
      return 'Rumor'
    case 'whale_watch':
      return 'Whale Watch'
    case 'expose':
      return 'Exposé'
    default:
      return '—'
  }
}

export function exposureDeltaLabel(before: number, after: number): string {
  const delta = after - before
  if (delta > 0) {
    return `+${delta} exposure`
  }
  if (delta < 0) {
    return `${delta} exposure`
  }
  return 'No exposure change'
}

export function quietPctLabel(bps: number): string {
  const percent = bps / 100
  const text = Number.isInteger(percent) ? String(percent) : percent.toFixed(2).replace(/0+$/, '').replace(/\.$/, '')
  return `${text}% FVM`
}

export function quietDecisionMeta(decision: string): {
  label: string
  tone: 'profit' | 'warn' | 'loss'
  note: string
} {
  switch (decision) {
    case 'accept':
      return {
        label: 'Counterparty will accept',
        tone: 'profit',
        note: 'Confirming settles the Quiet deal immediately with no public print.',
      }
    case 'counter':
      return {
        label: 'Counterparty will counter',
        tone: 'warn',
        note: 'They will request an adjusted Vault top-up before settling.',
      }
    default:
      return {
        label: 'Counterparty will decline',
        tone: 'loss',
        note: 'Improve the terms, percentages or top-up before confirming.',
      }
  }
}

export function quietDealStatusLabel(status: string): string {
  switch (status) {
    case 'pending_partner':
      return 'Pending partner'
    case 'countered':
      return 'Countered'
    case 'pending_profile':
      return 'Needs your answer'
    case 'settled':
      return 'Settled'
    case 'declined':
      return 'Declined'
    case 'cancelled':
      return 'Cancelled'
    case 'expired':
      return 'Expired'
    default:
      return humanizeKey(status)
  }
}

export function quietDealStatusTone(status: string): 'profit' | 'info' | 'lavender' | 'loss' | 'neutral' | 'outline' {
  switch (status) {
    case 'settled':
      return 'profit'
    case 'pending_profile':
      return 'info'
    case 'countered':
      return 'lavender'
    case 'pending_partner':
      return 'neutral'
    case 'declined':
      return 'loss'
    default:
      return 'outline'
  }
}

export function quietDealNeedsAnswer(deal: QuietDeal, profileId: string): boolean {
  return (
    deal.profile_id === profileId &&
    deal.initiator === 'counterparty' &&
    deal.status === 'pending_profile'
  )
}

export function quietDealCanAccept(deal: QuietDeal, profileId: string): boolean {
  if (deal.profile_id !== profileId) {
    return false
  }
  return deal.status === 'countered' || quietDealNeedsAnswer(deal, profileId)
}

export interface QuietInstanceSummaryLike {
  instance_id: string
  sku?: string | null
  display_name?: string | null
  qty?: number | null
}

export interface QuietLineContainer {
  give_instances?: string[]
  give_instance_summaries?: QuietInstanceSummaryLike[]
  receive_instances?: string[]
  receive_instance_summaries?: QuietInstanceSummaryLike[]
}

/** Formats instance line labels from server summary rows, falling back to
 * instance refs only when a summary row is unavailable. */
export function quietInstanceLineLabels(
  entry: QuietLineContainer,
  side: 'give' | 'receive',
  names?: SkuNameSource,
): string[] {
  const summaries =
    side === 'give' ? entry.give_instance_summaries : entry.receive_instance_summaries
  if (summaries && summaries.length > 0) {
    return summaries.map((summary) => {
      const displayName = summary.display_name?.trim()
      const resolved = displayName || resolveSkuName(summary.sku, names)
      return `${resolved} ×${summary.qty ?? 1}`
    })
  }
  const ids = side === 'give' ? entry.give_instances : entry.receive_instances
  return (ids ?? []).map((id) => instanceDisplayName(id))
}
