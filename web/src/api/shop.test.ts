import { afterEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from './client'
import { exchangeApi } from './endpoints'
import type { ShopTradeRequest } from './types'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function jsonResponse(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  })
}

const requestBody: ShopTradeRequest = {
  give_instances: ['inst_1'],
  give_stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
  receive_items: [
    { sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1167 },
    { instance_id: 'inst_house_1', qty: 1, expected_unit_price_cents: 56400 },
  ],
  expected_give_value_cents: 54,
  expected_receive_value_cents: 58734,
  expected_topup_cents: 58680,
}

describe('exchangeApi shop endpoints', () => {
  it('queries the shop catalog with exact params and ETag revalidation cache mode', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse({
        revision: 4,
        world_time_ms: 1_000_000,
        items: [],
        total: 0,
        page: 2,
        per_page: 48,
        total_pages: 1,
        facets: { categories: [], rarities: [], collections: [], wears: [], editions: [] },
      }),
    )
    vi.stubGlobal('fetch', fetchMock)
    const response = await exchangeApi.shopItems({
      search: 'ak',
      categories: 'rifles,knives',
      rarity: 'rarity_rare',
      collection: 'collection-set-dust',
      wear: 'fn',
      edition: 'stattrak',
      only_promo: true,
      in_stock: true,
      min_price_cents: 100,
      max_price_cents: 5000,
      min_discount_bps: 1000,
      sort: 'price_asc',
      page: 2,
      per_page: 48,
    })
    expect(response.revision).toBe(4)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    const parsed = new URL(url, 'http://localhost')
    expect(parsed.pathname).toBe('/api/exchange/shop/items')
    expect([...parsed.searchParams.keys()]).toEqual([
      'search',
      'categories',
      'rarity',
      'collection',
      'wear',
      'edition',
      'only_promo',
      'in_stock',
      'min_price_cents',
      'max_price_cents',
      'min_discount_bps',
      'sort',
      'page',
      'per_page',
    ])
    expect(parsed.searchParams.get('categories')).toBe('rifles,knives')
    expect(parsed.searchParams.get('only_promo')).toBe('true')
    expect(parsed.searchParams.get('in_stock')).toBe('true')
    expect(parsed.searchParams.get('sort')).toBe('price_asc')
    expect(init.method).toBe('GET')
    expect(init.credentials).toBe('same-origin')
    expect(init.cache).toBe('no-cache')
    expect(init.headers).toMatchObject({ Accept: 'application/json' })
    expect(init.headers).not.toHaveProperty('X-Idempotency-Key')
  })

  it('posts preview with exact ShopTradeRequest fields and no idempotency header', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse({
        revision: 5,
        world_time_ms: 1_000_000,
        valid: true,
        can_execute: true,
        all_available: true,
        sufficient_balance: true,
        give_lines: [],
        receive_lines: [],
        changed_lines: [],
        issues: [],
        give_value_cents: 54,
        receive_value_cents: 58734,
        promo_savings_cents: 0,
        required_topup_cents: 58680,
        excess_give_value_cents: 0,
        give_exceeds_receive: false,
        wallet_vault_cents: 100_000,
        vault_balance_after_cents: 41_320,
        shortfall_cents: 0,
        give_item_count: 3,
        receive_item_count: 3,
        expected_give_value_cents: 54,
        expected_receive_value_cents: 58734,
        expected_topup_cents: 58680,
      }),
    )
    vi.stubGlobal('fetch', fetchMock)
    const preview = await exchangeApi.shopPreview(requestBody)
    expect(preview.can_execute).toBe(true)
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/exchange/shop/preview')
    expect(init.method).toBe('POST')
    expect(init.headers).toMatchObject({
      Accept: 'application/json',
      'Content-Type': 'application/json',
    })
    expect(init.headers).not.toHaveProperty('X-Idempotency-Key')
    expect(init.body).toBe(JSON.stringify(requestBody))
  })

  it('posts execute with the required X-Idempotency-Key header and exact body', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse({
        revision: 6,
        world_time_ms: 1_000_000,
        give_lines: [],
        receive_lines: [],
        give_value_cents: 54,
        receive_value_cents: 58734,
        promo_savings_cents: 0,
        required_topup_cents: 58680,
        balance_before_cents: 100_000,
        balance_after_cents: 41_320,
        ledger_entry_id: 9,
        lock_until_ms: 2_800_000,
        tape_entry_ids: [1, 2],
        purchased_instances: ['inst_house_1'],
        purchased_stacks: [],
        removed_instances: ['inst_1'],
        removed_stacks: [],
        give_item_count: 3,
        receive_item_count: 3,
        message: 'Shop trade complete',
      }),
    )
    vi.stubGlobal('fetch', fetchMock)
    const result = await exchangeApi.shopExecute(requestBody, 'shop-key-1')
    expect(result.balance_after_cents).toBe(41_320)
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/exchange/shop/execute')
    expect(init.method).toBe('POST')
    expect(init.headers).toMatchObject({
      Accept: 'application/json',
      'Content-Type': 'application/json',
      'X-Idempotency-Key': 'shop-key-1',
    })
    expect(init.body).toBe(JSON.stringify(requestBody))
  })

  it('maps typed shop errors with extras into ApiError', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse(
        {
          error: {
            code: 'shop_trade_conflict',
            message: 'Shop trade quote changed',
            changed_lines: [
              {
                index: 0,
                sku: 'sticker-103_stack',
                instance_id: null,
                expected_unit_price_cents: 1167,
                current_unit_price_cents: 1300,
                available: 4,
                reason: 'price_changed',
                message: 'price changed',
              },
            ],
            new_total_cents: 2600,
            give_value_cents: 54,
            required_topup_cents: 2546,
          },
        },
        409,
      ),
    )
    vi.stubGlobal('fetch', fetchMock)
    await expect(exchangeApi.shopExecute(requestBody, 'shop-key-2')).rejects.toMatchObject({
      status: 409,
      code: 'shop_trade_conflict',
    })
    try {
      await exchangeApi.shopExecute(requestBody, 'shop-key-2')
    } catch (error) {
      expect(error).toBeInstanceOf(ApiError)
      const apiError = error as ApiError
      expect(apiError.extra('new_total_cents')).toBe(2600)
      expect(apiError.extra('required_topup_cents')).toBe(2546)
      expect(apiError.extra<unknown[]>('changed_lines')).toHaveLength(1)
    }
  })

  it('maps insufficient_shop_value and insufficient_funds extras', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(
          {
            error: {
              code: 'insufficient_shop_value',
              message: 'Give exceeds receive',
              give_value_cents: 5000,
              receive_value_cents: 1200,
            },
          },
          409,
        ),
      ),
    )
    try {
      await exchangeApi.shopExecute(requestBody, 'shop-key-3')
    } catch (error) {
      expect(error).toBeInstanceOf(ApiError)
      const apiError = error as ApiError
      expect(apiError.code).toBe('insufficient_shop_value')
      expect(apiError.extra('give_value_cents')).toBe(5000)
      expect(apiError.extra('receive_value_cents')).toBe(1200)
    }

    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(
          {
            error: {
              code: 'insufficient_funds',
              message: 'Insufficient Vault Balance',
              required_cents: 2546,
              available_cents: 1000,
            },
          },
          400,
        ),
      ),
    )
    try {
      await exchangeApi.shopExecute(requestBody, 'shop-key-4')
    } catch (error) {
      expect(error).toBeInstanceOf(ApiError)
      const apiError = error as ApiError
      expect(apiError.code).toBe('insufficient_funds')
      expect(apiError.extra('required_cents')).toBe(2546)
      expect(apiError.extra('available_cents')).toBe(1000)
    }
  })
})
