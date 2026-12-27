/** Shared generated-agent lifecycle/filter/activity presentation helpers. */

import type { RivalView } from '../api/types'
import { humanizeKey } from './format'

export type AgentStatusTone = 'profit' | 'neutral' | 'loss' | 'info'

export const AGENT_ARCHETYPE_OPTIONS = [
  { value: 'market_maker', label: 'Market maker' },
  { value: 'flipper', label: 'Flipper' },
  { value: 'sniper', label: 'Sniper' },
  { value: 'collector_fund', label: 'Collector fund' },
  { value: 'whale', label: 'Whale' },
  { value: 'casual_cohort', label: 'Casual cohort' },
  { value: 'unboxer_alchemist', label: 'Unboxer alchemist' },
  { value: 'analyst', label: 'Analyst' },
] as const

export const AGENT_STATUS_OPTIONS = [
  { value: 'all', label: 'All statuses' },
  { value: 'active', label: 'Active' },
  { value: 'former', label: 'Former' },
  { value: 'retired', label: 'Retired' },
  { value: 'bankrupt', label: 'Bankrupt' },
] as const

export function normalizeAgentStatus(status: string | null | undefined): string {
  const value = status?.trim().toLowerCase()
  return value || 'active'
}

export function isActiveAgentStatus(status: string | null | undefined): boolean {
  return normalizeAgentStatus(status) === 'active'
}

export function agentStatusLabel(status: string | null | undefined): string {
  switch (normalizeAgentStatus(status)) {
    case 'active':
      return 'Active'
    case 'former':
      return 'Former'
    case 'retired':
      return 'Retired'
    case 'bankrupt':
      return 'Bankrupt'
    default:
      return humanizeKey(normalizeAgentStatus(status))
  }
}

export function agentStatusTone(status: string | null | undefined): AgentStatusTone {
  switch (normalizeAgentStatus(status)) {
    case 'active':
      return 'profit'
    case 'bankrupt':
      return 'loss'
    case 'former':
    case 'retired':
      return 'neutral'
    default:
      return 'info'
  }
}

/** Explicit empty-activity copy: "yet" is reserved for genuinely active firms. */
export function agentNoActivityCopy(status: string | null | undefined): string {
  return isActiveAgentStatus(status)
    ? 'No public activity yet.'
    : 'No public activity recorded before this firm became inactive.'
}

export function rivalNoPrintsCopy(status: string | null | undefined): string {
  return isActiveAgentStatus(status)
    ? 'No public prints yet.'
    : 'No public activity recorded before this firm became inactive.'
}

export function rivalNoSharedSkuCopy(status: string | null | undefined): string {
  return isActiveAgentStatus(status)
    ? 'No overlapping tape activity yet.'
    : 'No shared tape activity on record.'
}

/** Maps the server direction enum `first_shared_move` to public copy (never a SKU). */
export function firstSharedMoveCopy(firstSharedMove: string | null | undefined): string | null {
  switch (firstSharedMove?.trim().toLowerCase()) {
    case 'profile':
      return 'You moved first on a shared SKU.'
    case 'rival':
      return 'Rival moved first on a shared SKU.'
    case 'none':
    default:
      return null
  }
}

export function rivalRecentMoveCopy({
  status,
  prints,
  latestSubject,
  firstSharedMove,
}: {
  status: string | null | undefined
  prints: number
  latestSubject?: string | null
  /** Server direction enum: `profile` | `rival` | `none`. */
  firstSharedMove?: string | null
}): string {
  const subject = latestSubject?.trim()
  if (subject) {
    return subject
  }
  const sharedCopy = firstSharedMoveCopy(firstSharedMove)
  if (sharedCopy) {
    return sharedCopy
  }
  if (!isActiveAgentStatus(status)) {
    return 'Archived firm — no recent public moves.'
  }
  if (prints > 0) {
    return 'Recent public activity on the tape.'
  }
  return 'No public activity yet.'
}

export interface PublicFirmLedgerSummary {
  publicVolumeCents: number
  publicPnlCents: number
  sharedSkus: string[]
  auctionWins: number
  wantedPosts: number
  challengesPlayed: number
  challengesWon: number
}

/** Maps the firm-level public `firm.ledger` summary from `/api/rivals/{id}`. */
export function publicFirmLedger(
  firm: Pick<RivalView, 'public_volume_cents' | 'ledger'>,
): PublicFirmLedgerSummary {
  const ledger = firm.ledger
  return {
    publicVolumeCents: firm.public_volume_cents ?? ledger?.rival_volume_cents ?? 0,
    publicPnlCents: ledger?.rival_public_pnl_cents ?? 0,
    sharedSkus: ledger?.shared_skus ?? [],
    auctionWins: ledger?.rival_auction_wins ?? 0,
    wantedPosts: ledger?.rival_wanted_posts ?? 0,
    challengesPlayed: ledger?.challenges_played ?? 0,
    challengesWon: ledger?.challenges_won ?? 0,
  }
}

export function capitalTierLabel(tier: number | null | undefined): string {
  if (tier == null || !Number.isFinite(tier) || tier <= 0) {
    return 'Unrated'
  }
  return `Tier ${Math.trunc(tier)}`
}

export function workflowRoleLabel(role: string): string {
  return humanizeKey(role)
}
