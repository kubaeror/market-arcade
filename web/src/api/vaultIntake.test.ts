import { afterEach, describe, expect, it, vi } from 'vitest'

import type { VaultIntakeResponse, VaultIntakeSkuSummary } from './types'
import { fetchAllVaultIntake, fetchVaultIntakeForSkus } from './vaultIntake'

function row(sku: string): VaultIntakeSkuSummary {
  return {
    sku,
    category: 'rifles',
    stock_units: 1,
    target_units_micro: 1_000_000,
    soft_cap_units: 2,
    hard_cap_units: 3,
    intake_state: 'open',
    category_state: 'open',
    demand_score_bps: 10_000,
    demand_label: 'steady',
    days_of_supply: 99,
  }
}

function response(
  items: VaultIntakeSkuSummary[],
  page: number,
  perPage: number,
  totalPages: number,
): VaultIntakeResponse {
  return {
    categories: [],
    items,
    total: items.length,
    page,
    per_page: perPage,
    total_pages: totalPages,
    user_quota: null,
    quota_reset_at_ms: null,
    window_ms: 86_400_000,
    revision: 1,
    world_time_ms: 0,
  }
}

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

describe('vault intake API helpers', () => {
  it('fetches all bounded intake pages for screener consumers', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      expect(url.pathname).toBe('/api/vault/intake')
      const page = Number(url.searchParams.get('page') ?? '1')
      const perPage = Number(url.searchParams.get('per_page') ?? '100')
      expect(perPage).toBe(500)
      if (page === 1) {
        return jsonResponse(response([row('a'), row('b')], 1, 500, 3))
      }
      if (page === 2) {
        return jsonResponse(response([row('c')], 2, 500, 3))
      }
      return jsonResponse(response([row('d')], 3, 500, 3))
    })
    vi.stubGlobal('fetch', fetchMock)
    const all = await fetchAllVaultIntake()
    expect(fetchMock).toHaveBeenCalledTimes(3)
    expect(all.items.map((item) => item.sku)).toEqual(['a', 'b', 'c', 'd'])
    expect(all.total).toBe(2)
    expect(all.total_pages).toBe(3)
  })

  it('chunks SKU-filtered intake lookups and merges sorted rows', async () => {
    const requests: string[][] = []
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      expect(url.pathname).toBe('/api/vault/intake')
      const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
      requests.push(skus)
      expect(Number(url.searchParams.get('per_page'))).toBe(skus.length)
      return jsonResponse(response(skus.map(row), 1, skus.length, 1))
    })
    vi.stubGlobal('fetch', fetchMock)
    const skus = [
      'sku-z',
      ...Array.from({ length: 120 }, (_, index) => `sku-${String(index).padStart(3, '0')}`),
      'sku-z',
    ]
    const result = await fetchVaultIntakeForSkus(skus)
    expect(requests).toHaveLength(2)
    expect(requests.every((chunk) => chunk.length <= 100)).toBe(true)
    expect(requests.flat()).toHaveLength(121)
    expect(result?.items).toHaveLength(121)
    expect(result?.items.map((item) => item.sku)).toEqual([...result!.items.map((item) => item.sku)].sort())
    expect(result?.total).toBe(121)
  })

  it('skips the request when no SKUs are supplied', async () => {
    const fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)
    expect(await fetchVaultIntakeForSkus([])).toBeNull()
    expect(fetchMock).not.toHaveBeenCalled()
  })
})
