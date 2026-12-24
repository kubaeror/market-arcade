import { afterEach, describe, expect, it, vi } from 'vitest'

import { autoBuyApi } from './endpoints'

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

describe('autoBuyApi endpoints', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('uses the documented routes and payloads', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input)
      const method = init?.method ?? 'GET'
      if (url === '/api/me/auto-buy-rules' && method === 'GET') {
        return jsonResponse({ revision: 1, world_time_ms: 1, total: 0, items: [] })
      }
      if (url === '/api/me/auto-buy-rules' && method === 'POST') {
        return jsonResponse({ revision: 2, world_time_ms: 1, total: 1, items: [] })
      }
      if (url === '/api/me/auto-buy-rules/abr_000001' && method === 'PATCH') {
        return jsonResponse({ revision: 3, world_time_ms: 1, total: 1, items: [] })
      }
      if (url === '/api/me/auto-buy-rules/abr_000001/toggle' && method === 'POST') {
        return jsonResponse({ revision: 4, world_time_ms: 1, total: 1, items: [] })
      }
      if (url === '/api/me/auto-buy-rules/abr_000001' && method === 'DELETE') {
        return jsonResponse({ revision: 5, world_time_ms: 1, total: 0, items: [] })
      }
      throw new Error(`unexpected ${method} ${url}`)
    })
    await autoBuyApi.list()
    await autoBuyApi.create({ label: 'Rule', max_unit_price_cents: 100, budget_cents: 1000 })
    await autoBuyApi.update('abr_000001', { enabled: false, min_discount_bps: null })
    await autoBuyApi.toggle('abr_000001', true)
    await autoBuyApi.remove('abr_000001')
    expect(fetchMock).toHaveBeenCalledTimes(5)
    const calls = fetchMock.mock.calls.map(([input, init]) => ({
      url: String(input),
      method: init?.method,
      body: init?.body ? JSON.parse(String(init.body)) : undefined,
    }))
    expect(calls.map((call) => `${call.method} ${call.url}`)).toEqual([
      'GET /api/me/auto-buy-rules',
      'POST /api/me/auto-buy-rules',
      'PATCH /api/me/auto-buy-rules/abr_000001',
      'POST /api/me/auto-buy-rules/abr_000001/toggle',
      'DELETE /api/me/auto-buy-rules/abr_000001',
    ])
    expect(calls[1].body).toEqual({
      label: 'Rule',
      max_unit_price_cents: 100,
      budget_cents: 1000,
    })
    expect(calls[2].body).toEqual({ enabled: false, min_discount_bps: null })
    expect(calls[3].body).toEqual({ enabled: true })
  })
})
