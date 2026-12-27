import { afterEach, describe, expect, it, vi } from 'vitest'

import { leagueApi } from './domainApi'
import { agentsApi } from './endpoints'

function jsonResponse(body: unknown) {
  return {
    ok: true,
    status: 200,
    text: async () => JSON.stringify(body),
  } as Response
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('generated-agent API clients', () => {
  it('bounds agent directory params before requesting', async () => {
    const fetchMock = vi.fn(async (_input: RequestInfo | URL, _init?: RequestInit) =>
      jsonResponse({
        items: [],
        total: 0,
        limit: 20,
        next_cursor: null,
        revision: 1,
        world_time_ms: 1,
      }),
    )
    vi.stubGlobal('fetch', fetchMock)
    await agentsApi.directory({
      query: `  ${'x'.repeat(150)}  `,
      archetype: 'flipper',
      status: 'former',
      limit: 9_999,
      cursor: 'x'.repeat(200),
    })
    const callUrl = String(fetchMock.mock.calls[0]?.[0])
    const url = new URL(callUrl, 'http://localhost')
    expect(url.pathname).toBe('/api/agents')
    expect(url.searchParams.get('query')).toHaveLength(100)
    expect(url.searchParams.get('archetype')).toBe('flipper')
    expect(url.searchParams.get('status')).toBe('former')
    expect(url.searchParams.get('limit')).toBe('100')
    expect(url.searchParams.has('cursor')).toBe(false)

    await agentsApi.directory({ archetype: 'all', status: 'all' })
    const defaultUrl = new URL(String(fetchMock.mock.calls[1]?.[0]), 'http://localhost')
    expect(defaultUrl.searchParams.get('limit')).toBe('20')
    expect(defaultUrl.searchParams.has('archetype')).toBe(false)
    expect(defaultUrl.searchParams.has('status')).toBe(false)
  })

  it('encodes agent profile ids and bounds leaderboard cursor filters', async () => {
    const fetchMock = vi.fn(async (_input: RequestInfo | URL, _init?: RequestInit) =>
      jsonResponse({}),
    )
    vi.stubGlobal('fetch', fetchMock)
    await agentsApi.profile('firm / name')
    expect(String(fetchMock.mock.calls[0]?.[0])).toBe('/api/agents/firm%20%2F%20name')

    await agentsApi.narratives()
    expect(String(fetchMock.mock.calls[1]?.[0])).toBe('/api/narratives')
    await agentsApi.legacyHall()
    expect(String(fetchMock.mock.calls[2]?.[0])).toBe('/api/legacy-hall')

    await leagueApi.leaderboard({
      type: 'bots',
      division: '  gold  ',
      query: '  aurora  ',
      archetype: 'flipper',
      status: 'former',
      limit: 0,
      cursor: ` ${'x'.repeat(201)} `,
    })
    const url = new URL(String(fetchMock.mock.calls[3]?.[0]), 'http://localhost')
    expect(url.pathname).toBe('/api/leaderboard')
    expect(url.searchParams.get('type')).toBe('bots')
    expect(url.searchParams.get('division')).toBe('gold')
    expect(url.searchParams.get('query')).toBe('aurora')
    expect(url.searchParams.get('archetype')).toBe('flipper')
    expect(url.searchParams.get('status')).toBe('former')
    expect(url.searchParams.get('limit')).toBe('25')
    expect(url.searchParams.has('cursor')).toBe(false)
  })
})
