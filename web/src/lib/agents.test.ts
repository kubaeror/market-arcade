import { describe, expect, it } from 'vitest'

import {
  AGENT_ARCHETYPE_OPTIONS,
  AGENT_STATUS_OPTIONS,
  agentNoActivityCopy,
  agentStatusLabel,
  agentStatusTone,
  firstSharedMoveCopy,
  isActiveAgentStatus,
  publicFirmLedger,
  rivalNoPrintsCopy,
  rivalNoSharedSkuCopy,
  rivalRecentMoveCopy,
} from './agents'
import { makeRival } from '../test/agentFixtures'

describe('agent presentation helpers', () => {
  it('exposes canonical archetype and lifecycle filter options', () => {
    expect(AGENT_ARCHETYPE_OPTIONS.map((option) => option.value)).toEqual([
      'market_maker',
      'flipper',
      'sniper',
      'collector_fund',
      'whale',
      'casual_cohort',
      'unboxer_alchemist',
      'analyst',
    ])
    expect(AGENT_ARCHETYPE_OPTIONS[0]?.label).toBe('Market maker')
    expect(AGENT_STATUS_OPTIONS.map((option) => option.value)).toEqual([
      'all',
      'active',
      'former',
      'retired',
      'bankrupt',
    ])
  })

  it('maps lifecycle statuses to labels/tones and defaults legacy rows to active', () => {
    expect(agentStatusLabel('active')).toBe('Active')
    expect(agentStatusLabel('former')).toBe('Former')
    expect(agentStatusLabel('retired')).toBe('Retired')
    expect(agentStatusLabel('bankrupt')).toBe('Bankrupt')
    expect(agentStatusLabel('')).toBe('Active')
    expect(agentStatusTone('active')).toBe('profit')
    expect(agentStatusTone('former')).toBe('neutral')
    expect(agentStatusTone('retired')).toBe('neutral')
    expect(agentStatusTone('bankrupt')).toBe('loss')
    expect(isActiveAgentStatus(undefined)).toBe(true)
    expect(isActiveAgentStatus('Active')).toBe(true)
    expect(isActiveAgentStatus('retired')).toBe(false)
    expect(isActiveAgentStatus('bankrupt')).toBe(false)
  })

  it('uses explicit no-activity copy for active versus archived firms', () => {
    expect(agentNoActivityCopy('active')).toBe('No public activity yet.')
    expect(agentNoActivityCopy('retired')).toBe(
      'No public activity recorded before this firm became inactive.',
    )
    expect(agentNoActivityCopy('bankrupt')).toBe(
      'No public activity recorded before this firm became inactive.',
    )
    expect(rivalNoPrintsCopy('active')).toBe('No public prints yet.')
    expect(rivalNoPrintsCopy('retired')).toBe(
      'No public activity recorded before this firm became inactive.',
    )
    expect(rivalNoPrintsCopy('former')).toBe(
      'No public activity recorded before this firm became inactive.',
    )
    expect(rivalNoPrintsCopy('bankrupt')).toBe(
      'No public activity recorded before this firm became inactive.',
    )
    expect(rivalNoSharedSkuCopy('active')).toBe('No overlapping tape activity yet.')
    expect(rivalNoSharedSkuCopy('former')).toBe('No shared tape activity on record.')
  })

  it('maps first_shared_move direction enum values to public copy (never SKUs)', () => {
    expect(firstSharedMoveCopy('profile')).toBe('You moved first on a shared SKU.')
    expect(firstSharedMoveCopy('rival')).toBe('Rival moved first on a shared SKU.')
    expect(firstSharedMoveCopy('none')).toBeNull()
    expect(firstSharedMoveCopy('crate-4090_stack')).toBeNull()
    expect(firstSharedMoveCopy(undefined)).toBeNull()
  })

  it('derives recent move copy without claiming archived firms are merely waiting', () => {
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 3,
        latestSubject: 'Bought 4 cases',
        firstSharedMove: 'profile',
      }),
    ).toBe('Bought 4 cases')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 3,
        latestSubject: '',
        firstSharedMove: 'profile',
      }),
    ).toBe('You moved first on a shared SKU.')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 3,
        latestSubject: '',
        firstSharedMove: 'rival',
      }),
    ).toBe('Rival moved first on a shared SKU.')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 3,
        latestSubject: '',
        firstSharedMove: 'none',
      }),
    ).toBe('Recent public activity on the tape.')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 3,
        latestSubject: '',
        firstSharedMove: 'crate-4090_stack',
      }),
    ).toBe('Recent public activity on the tape.')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 0,
        latestSubject: '',
        firstSharedMove: 'none',
      }),
    ).toBe('No public activity yet.')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 0,
        latestSubject: '',
        firstSharedMove: '',
      }),
    ).toBe('No public activity yet.')
    expect(
      rivalRecentMoveCopy({
        status: 'retired',
        prints: 0,
        latestSubject: '',
        firstSharedMove: 'none',
      }),
    ).toBe('Archived firm — no recent public moves.')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 5,
        latestSubject: '',
        firstSharedMove: '',
      }),
    ).toBe('Recent public activity on the tape.')
  })

  it('maps firm-level public ledger fields from the rival profile API', () => {
    const active = makeRival()
    const summary = publicFirmLedger({
      public_volume_cents: active.public_volume_cents,
      ledger: {
        rival_id: active.firm_id,
        shared_skus: ['crate-4090_stack'],
        profile_volume_cents: 0,
        rival_volume_cents: 765_432,
        profile_public_pnl_cents: 0,
        rival_public_pnl_cents: 85_000,
        profile_auction_wins: 0,
        rival_auction_wins: 2,
        profile_wanted_posts: 0,
        rival_wanted_posts: 3,
        first_shared_move: 'none',
        rivalry_score: 0,
        rivalry_label: 'Neutral',
        challenges_played: 4,
        challenges_won: 3,
      },
    })
    expect(summary).toEqual({
      publicVolumeCents: 765_432,
      publicPnlCents: 85_000,
      sharedSkus: ['crate-4090_stack'],
      auctionWins: 2,
      wantedPosts: 3,
      challengesPlayed: 4,
      challengesWon: 3,
    })
  })
})
