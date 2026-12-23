import { afterEach, describe, expect, it, vi } from 'vitest'

import type { ScreenerResponse } from './types'
import { fetchScreener } from './screener'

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

describe('screener API helper', () => {
  it('sends one compact GET with normalized conditions and saved screens', async () => {
    const response: ScreenerResponse = {
      items: [],
      total: 0,
      page: 2,
      per_page: 50,
      total_pages: 1,
      market_count: 38_346,
      consensus_count: 38_346,
      screens: [{ id: 'scr_1', total: 3, skus: ['sku_b', 'sku_a'] }],
      revision: 7,
      world_time_ms: 1_000,
    }
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      expect(url.pathname).toBe('/api/screener')
      expect(url.searchParams.get('page')).toBe('2')
      expect(url.searchParams.get('per_page')).toBe('50')
      expect(url.searchParams.get('logic')).toBe('or')
      expect(url.searchParams.get('sort')).toBe('top_volume')
      expect(url.searchParams.get('search')).toBe('banana')
      expect(JSON.parse(url.searchParams.get('conditions') ?? '[]')).toEqual([
        { field: 'spread_bps', op: 'gte', value: '800' },
        { field: 'intake_state', op: 'eq', value: 'open' },
      ])
      expect(JSON.parse(url.searchParams.get('screens') ?? '[]')).toEqual([
        {
          id: 'scr_1',
          logic: 'and',
          conditions: [{ field: 'demand_label', op: 'contains', value: 'heat' }],
          include_skus: true,
        },
        {
          id: 'disabled',
          logic: 'and',
          conditions: [],
          include_skus: false,
        },
      ])
      return jsonResponse(response)
    })
    vi.stubGlobal('fetch', fetchMock)
    const result = await fetchScreener({
      page: 2,
      perPage: 50,
      logic: 'or',
      search: '  banana  ',
      conditions: [
        { field: 'spread_bps', op: 'gte', value: ' 800 ' },
        { field: 'price_cents', op: 'gte', value: '   ' },
        { field: 'intake_state', op: 'eq', value: ' open ' },
      ],
      screens: [
        {
          id: 'scr_1',
          logic: 'and',
          conditions: [{ field: 'demand_label', op: 'contains', value: ' heat ' }],
          include_skus: true,
        },
        {
          id: 'disabled',
          logic: 'and',
          conditions: [],
          include_skus: false,
        },
      ],
    })
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(result.market_count).toBe(38_346)
    expect(result.screens[0].skus).toEqual(['sku_b', 'sku_a'])
  })

  it('omits empty conditions, search and screens from the query string', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      expect(url.searchParams.has('conditions')).toBe(false)
      expect(url.searchParams.has('search')).toBe(false)
      expect(url.searchParams.has('screens')).toBe(false)
      expect(url.searchParams.get('page')).toBe('1')
      return jsonResponse({
        items: [],
        total: 0,
        page: 1,
        per_page: 50,
        total_pages: 1,
        market_count: 1,
        consensus_count: 0,
        screens: [],
        revision: 1,
        world_time_ms: 0,
      } satisfies ScreenerResponse)
    })
    vi.stubGlobal('fetch', fetchMock)
    await fetchScreener({
      page: 1,
      perPage: 50,
      logic: 'and',
      conditions: [{ field: 'spread_bps', op: 'gte', value: ' ' }],
      screens: [],
    })
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })

  it('chunks more than 8 saved screens into follow-up queries without dropping any', async () => {
    const requests: Array<URLSearchParams> = []
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      requests.push(url.searchParams)
      const screens = JSON.parse(url.searchParams.get('screens') ?? '[]') as Array<{
        id: string
        include_skus?: boolean
      }>
      return jsonResponse({
        items: [],
        total: 0,
        page: Number(url.searchParams.get('page') ?? '1'),
        per_page: Number(url.searchParams.get('per_page') ?? '50'),
        total_pages: 1,
        market_count: 1,
        consensus_count: 0,
        screens: screens.map((screen) => ({
          id: screen.id,
          total: 1,
          ...(screen.include_skus ? { skus: [screen.id] } : {}),
        })),
        revision: 1,
        world_time_ms: 0,
      } satisfies ScreenerResponse)
    })
    vi.stubGlobal('fetch', fetchMock)
    const screens = Array.from({ length: 37 }, (_, index) => ({
      id: `s${index}`,
      logic: 'and' as const,
      conditions: [{ field: 'price_cents', op: 'gte', value: '1' }],
      include_skus: index % 2 === 0,
    }))
    const result = await fetchScreener({
      page: 1,
      perPage: 50,
      logic: 'and',
      conditions: [],
      screens,
    })
    expect(fetchMock).toHaveBeenCalledTimes(5)
    expect(result.screens).toHaveLength(37)
    expect(result.screens.map((screen) => screen.id)).toEqual(
      screens.map((screen) => screen.id),
    )
    expect(result.screens[0].skus).toEqual(['s0'])
    expect(requests[0].get('per_page')).toBe('50')
    expect(requests[1].get('per_page')).toBe('1')
    expect(requests.map((params) => JSON.parse(params.get('screens') ?? '[]').length))
      .toEqual([8, 8, 8, 8, 5])
  })

  it('validates condition/screen bounds locally instead of sending invalid requests', async () => {
    const fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)
    const baseRequest = {
      page: 1,
      perPage: 50,
      logic: 'and' as const,
      conditions: [],
      screens: [],
    }
    await expect(
      fetchScreener({
        ...baseRequest,
        conditions: Array.from({ length: 33 }, () => ({
          field: 'price_cents',
          op: 'gte',
          value: '1',
        })),
      }),
    ).rejects.toThrow(/At most 32 conditions/)
    await expect(
      fetchScreener({
        ...baseRequest,
        conditions: [
          { field: 'category', op: 'contains', value: 'x'.repeat(129) },
        ],
      }),
    ).rejects.toThrow(/128 characters or fewer/)
    await expect(
      fetchScreener({
        ...baseRequest,
        conditions: [{ field: 'unknown_field', op: 'eq', value: '1' }],
      }),
    ).rejects.toThrow(/Unknown condition field/)
    await expect(
      fetchScreener({
        ...baseRequest,
        conditions: [{ field: 'price_cents', op: 'nope', value: '1' }],
      }),
    ).rejects.toThrow(/Unknown condition operator/)
    await expect(
      fetchScreener({
        ...baseRequest,
        screens: [
          {
            id: 'bad_screen',
            logic: 'and',
            conditions: Array.from({ length: 33 }, () => ({
              field: 'price_cents',
              op: 'gte',
              value: '1',
            })),
            include_skus: true,
          },
        ],
      }),
    ).rejects.toThrow(/At most 32 conditions/)
    expect(fetchMock).not.toHaveBeenCalled()
  })
})
