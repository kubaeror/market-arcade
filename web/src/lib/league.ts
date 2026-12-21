/** Formatting/filter helpers for leaderboard, rivals and league views. */

import type { LeaderboardItem, RivalryLedgerEntry } from '../api/types'

export function capitalConditionLabel(condition: string): string {
  switch (condition.toLowerCase()) {
    case 'deep':
      return 'Deep'
    case 'stretching':
      return 'Stretching'
    case 'thin':
      return 'Thin'
    default:
      return condition ? condition[0].toUpperCase() + condition.slice(1) : 'Unknown'
  }
}

export function capitalConditionTone(condition: string): 'profit' | 'warn' | 'loss' {
  switch (condition.toLowerCase()) {
    case 'deep':
      return 'profit'
    case 'stretching':
      return 'warn'
    default:
      return 'loss'
  }
}

export function leagueStatusTone(
  status: string,
): 'profit' | 'warn' | 'loss' | 'neutral' | 'lavender-dim' {
  switch (status.toLowerCase()) {
    case 'active':
    case 'promoted':
    case 'champion':
      return 'profit'
    case 'inactive':
      return 'neutral'
    case 'demoted':
      return 'loss'
    case 'provisional':
      return 'lavender-dim'
    default:
      return 'neutral'
  }
}

export function formatDrawdownBps(bps: number | null | undefined): string {
  if (bps == null || !Number.isFinite(bps)) {
    return '—'
  }
  return `${(Math.abs(bps) / 100).toFixed(1)}%`
}

export function leaderboardFilterItems(
  items: LeaderboardItem[],
  type: 'all' | 'profiles' | 'bots',
  archetype = 'all',
): LeaderboardItem[] {
  return items.filter((item) => {
    if (type === 'profiles' && item.participant_type !== 'profile') {
      return false
    }
    if (type === 'bots' && item.participant_type === 'profile') {
      return false
    }
    if (archetype !== 'all' && (item.archetype ?? '') !== archetype) {
      return false
    }
    return true
  })
}

export function uniqueArchetypes(items: LeaderboardItem[]): string[] {
  const set = new Set<string>()
  for (const item of items) {
    if (item.archetype) {
      set.add(item.archetype)
    }
  }
  return [...set].sort()
}

export interface RivalrySummary {
  leader: 'profile' | 'rival' | 'even'
  contests: number
  profileWins: number
  rivalWins: number
  capitalSpentCents: number
  pnlEdgeCents: number
}

/** Derives a readable ledger summary from server-computed public stats. */
export function rivalrySummary(ledger: RivalryLedgerEntry): RivalrySummary {
  const contests = ledger.challenges_played
  const profileWins = ledger.challenges_won
  const rivalWins = Math.max(0, contests - profileWins)
  let leader: RivalrySummary['leader'] = 'even'
  if (ledger.profile_public_pnl_cents > ledger.rival_public_pnl_cents) {
    leader = 'profile'
  } else if (ledger.rival_public_pnl_cents > ledger.profile_public_pnl_cents) {
    leader = 'rival'
  }
  return {
    leader,
    contests,
    profileWins,
    rivalWins,
    capitalSpentCents: ledger.profile_volume_cents,
    pnlEdgeCents: ledger.profile_public_pnl_cents - ledger.rival_public_pnl_cents,
  }
}

export function rivalryLabelTone(label: string): 'loss' | 'warn' | 'lavender-dim' | 'profit' {
  const value = label.toLowerCase()
  if (value.includes('fierce')) {
    return 'loss'
  }
  if (value.includes('tense') || value.includes('strained')) {
    return 'warn'
  }
  if (value.includes('respect') || value.includes('warm')) {
    return 'profit'
  }
  return 'lavender-dim'
}
