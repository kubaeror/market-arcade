import { describe, expect, it } from 'vitest'

import {
  AGENT_DIRECTORY_DEFAULT_LIMIT,
  AGENT_DIRECTORY_MAX_LIMIT,
  LEADERBOARD_PAGE_LIMIT,
  computeTotalPages,
  normalizeAgentDirectoryQuery,
  normalizeCursor,
  normalizeLeaderboardQuery,
  normalizeListQuery,
  normalizeNotificationsQuery,
  normalizePortfolioHistoryQuery,
  normalizeSearchQuery,
  normalizeTapeQuery,
} from './cursorPagination'

describe('shared cursor pagination helpers', () => {
  it('normalizes search text and rejects oversized cursors', () => {
    expect(normalizeSearchQuery('  Aurora Capital  ')).toBe('Aurora Capital')
    expect(normalizeSearchQuery('   ')).toBeUndefined()
    expect(normalizeSearchQuery('x'.repeat(150))).toHaveLength(100)
    const multibyte = normalizeSearchQuery('é'.repeat(60))
    expect(multibyte).toBeDefined()
    expect(new TextEncoder().encode(multibyte).length).toBeLessThanOrEqual(100)
    expect(multibyte?.length).toBe(50)
    expect(normalizeCursor('  firm_001  ')).toBe('firm_001')
    expect(normalizeCursor('')).toBeUndefined()
    expect(normalizeCursor('x'.repeat(161), 160)).toBeUndefined()
    expect(normalizeCursor('x'.repeat(160), 160)).toHaveLength(160)
    expect(normalizeCursor('é'.repeat(101), 200)).toBeUndefined()
  })

  it('clamps agent directory params to bounded defaults and caps', () => {
    expect(normalizeAgentDirectoryQuery({})).toEqual({
      limit: AGENT_DIRECTORY_DEFAULT_LIMIT,
    })
    expect(
      normalizeAgentDirectoryQuery({
        query: '  aurora  ',
        archetype: 'all',
        status: 'all',
        limit: 9_999,
        cursor: 'firm_020',
      }),
    ).toEqual({
      query: 'aurora',
      limit: AGENT_DIRECTORY_MAX_LIMIT,
      cursor: 'firm_020',
    })
    expect(
      normalizeAgentDirectoryQuery({
        archetype: 'flipper',
        status: 'former',
        limit: 0,
        cursor: 'x'.repeat(200),
      }),
    ).toEqual({
      archetype: 'flipper',
      status: 'former',
      limit: AGENT_DIRECTORY_DEFAULT_LIMIT,
    })
    expect(
      normalizeAgentDirectoryQuery({
        archetype: 'bogus',
        status: 'bogus',
        query: 'x',
      }),
    ).toEqual({ query: 'x', limit: AGENT_DIRECTORY_DEFAULT_LIMIT })
  })

  it('clamps leaderboard params and defaults type/limit', () => {
    expect(normalizeLeaderboardQuery({})).toEqual({
      type: 'all',
      limit: LEADERBOARD_PAGE_LIMIT,
    })
    expect(
      normalizeLeaderboardQuery({
        type: 'bots',
        division: '  gold  ',
        query: '  aurora ',
        archetype: 'all',
        status: 'all',
        limit: 500,
        cursor: '1000:bot:firm_001',
      }),
    ).toEqual({
      type: 'bots',
      division: 'gold',
      query: 'aurora',
      limit: 200,
      cursor: '1000:bot:firm_001',
    })
    expect(
      normalizeLeaderboardQuery({
        type: 'invalid' as never,
        archetype: 'whale',
        status: 'former',
        limit: 0,
      }),
    ).toEqual({
      type: 'all',
      archetype: 'whale',
      status: 'former',
      limit: LEADERBOARD_PAGE_LIMIT,
    })
    expect(
      normalizeLeaderboardQuery({
        archetype: 'bogus',
        status: 'bogus',
      }),
    ).toEqual({ type: 'all', limit: LEADERBOARD_PAGE_LIMIT })
  })

  it('normalizes shared list/tape/history/notification cursor params', () => {
    expect(normalizeListQuery({})).toEqual({ limit: 50 })
    expect(normalizeListQuery({ limit: 9_999, cursor: ' p:25 ' })).toEqual({
      limit: 200,
      cursor: 'p:25',
    })
    expect(normalizeListQuery({ limit: 0, cursor: 'x'.repeat(161) })).toEqual({ limit: 50 })
    expect(normalizeTapeQuery({})).toEqual({ limit: 50 })
    expect(
      normalizeTapeQuery({ limit: 500, cursor: 42, rollup_ms: 300_000 }),
    ).toEqual({ limit: 200, cursor: '42', rollup_ms: 300_000 })
    expect(normalizeTapeQuery({ rollup_ms: 123_456 })).toEqual({ limit: 50 })
    expect(normalizePortfolioHistoryQuery({ limit: 500, cursor: 'p:2' })).toEqual({
      limit: 90,
      cursor: 'p:2',
    })
    expect(
      normalizeNotificationsQuery({
        limit: 999,
        query: '  ' + 'x'.repeat(150),
        cursor: 'p:3',
        unread: true,
        kind: '  test ',
      }),
    ).toEqual({
      limit: 100,
      query: 'x'.repeat(100),
      cursor: 'p:3',
      unread: true,
      kind: 'test',
    })
  })

  it('computes bounded page counts for 1k/2k fixtures', () => {
    expect(computeTotalPages(0, 20)).toBe(1)
    expect(computeTotalPages(1, 20)).toBe(1)
    expect(computeTotalPages(2_000, 20)).toBe(100)
    expect(computeTotalPages(1_000, 25)).toBe(40)
    expect(computeTotalPages(1, 0)).toBe(1)
  })
})
