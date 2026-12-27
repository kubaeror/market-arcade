import { describe, expect, it } from 'vitest'

import {
  AGENT_ARCHETYPE_OPTIONS,
  AGENT_STATUS_OPTIONS,
  agentNoActivityCopy,
  agentStatusLabel,
  agentStatusTone,
  isActiveAgentStatus,
  rivalNoPrintsCopy,
  rivalNoSharedSkuCopy,
  rivalRecentMoveCopy,
} from './agents'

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
      'No public activity recorded before this firm retired.',
    )
    expect(rivalNoSharedSkuCopy('active')).toBe('No overlapping tape activity yet.')
    expect(rivalNoSharedSkuCopy('former')).toBe('No shared tape activity on record.')
  })

  it('derives recent move copy without claiming archived firms are merely waiting', () => {
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 3,
        latestSubject: 'Bought 4 cases',
        firstSharedMove: '',
      }),
    ).toBe('Bought 4 cases')
    expect(
      rivalRecentMoveCopy({
        status: 'active',
        prints: 3,
        latestSubject: '',
        firstSharedMove: 'crate-4090_stack',
      }),
    ).toBe('First shared tape move: crate-4090_stack')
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
        firstSharedMove: '',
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
})
