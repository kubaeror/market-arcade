import { afterEach, describe, expect, it, vi } from 'vitest'

import { marketApi, portfolioApi, worldApi } from './endpoints'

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

describe('T49 paginated API clients', () => {
  it('bounds tape, notifications and portfolio history query params', async () => {
    const fetchMock = vi.fn(async (_input: RequestInfo | URL, _init?: RequestInit) =>
      jsonResponse({ items: [], total: 0 }),
    )
    vi.stubGlobal('fetch', fetchMock)

    await marketApi.tape({
      limit: 9_999,
      cursor: ` ${'c'.repeat(200)} `,
      rollup_ms: 123,
      sku: 'sticker-34_stack',
    })
    const tapeUrl = new URL(String(fetchMock.mock.calls[0]?.[0]), 'http://localhost')
    expect(tapeUrl.pathname).toBe('/api/tape')
    expect(tapeUrl.searchParams.get('limit')).toBe('200')
    expect(tapeUrl.searchParams.has('cursor')).toBe(false)
    expect(tapeUrl.searchParams.has('rollup_ms')).toBe(false)
    expect(tapeUrl.searchParams.get('sku')).toBe('sticker-34_stack')

    await worldApi.notifications({
      limit: 9_999,
      query: '  ' + 'x'.repeat(150),
      cursor: 'p:20',
      unread: true,
      kind: 'test',
    })
    const notificationsUrl = new URL(
      String(fetchMock.mock.calls[1]?.[0]),
      'http://localhost',
    )
    expect(notificationsUrl.pathname).toBe('/api/me/notifications')
    expect(notificationsUrl.searchParams.get('limit')).toBe('100')
    expect(notificationsUrl.searchParams.get('query')).toHaveLength(100)
    expect(notificationsUrl.searchParams.get('cursor')).toBe('p:20')
    expect(notificationsUrl.searchParams.get('unread')).toBe('true')
    expect(notificationsUrl.searchParams.get('kind')).toBe('test')

    await portfolioApi.history(500, 'p:90')
    const historyUrl = new URL(String(fetchMock.mock.calls[2]?.[0]), 'http://localhost')
    expect(historyUrl.pathname).toBe('/api/portfolio/history')
    expect(historyUrl.searchParams.get('limit')).toBe('500')
    expect(historyUrl.searchParams.get('cursor')).toBe('p:90')

    await marketApi.candles('sticker-34_stack', '5m', 20, {
      bucket_ticks: 2,
      cursor: 't:120',
    })
    const candlesUrl = new URL(String(fetchMock.mock.calls[3]?.[0]), 'http://localhost')
    expect(candlesUrl.searchParams.get('bucket_ticks')).toBe('2')
    expect(candlesUrl.searchParams.get('cursor')).toBe('t:120')
  })
})
