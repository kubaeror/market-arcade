import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { ShopTradePreview } from '../api/types'
import { ToastProvider } from '../components/ui/ToastProvider'
import { useShopTrade } from './useShopTrade'

const hoisted = vi.hoisted(() => ({
  shopPreview: vi.fn(),
  shopExecute: vi.fn(),
}))

vi.mock('../api/endpoints', () => ({
  exchangeApi: {
    shopPreview: hoisted.shopPreview,
    shopExecute: hoisted.shopExecute,
  },
}))

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

function preview(overrides: Partial<ShopTradePreview> = {}): ShopTradePreview {
  return {
    revision: 1,
    world_time_ms: 1_000_000,
    valid: true,
    can_execute: true,
    all_available: true,
    sufficient_balance: true,
    give_lines: [
      {
        index: 0,
        kind: 'stack',
        instance_id: null,
        sku: 'give_stack',
        qty: 1,
        unit_fvm_cents: 40,
        unit_value_cents: 33,
        line_value_cents: 33,
        promo_purchase: false,
        promo_guard_cap_cents: null,
      },
    ],
    receive_lines: [
      {
        index: 0,
        kind: 'stack',
        instance_id: null,
        sku: 'recv_stack',
        qty: 1,
        valid: true,
        reason: null,
        available: 3,
        stock_units: 5,
        normal_unit_price_cents: 2000,
        unit_price_cents: 1200,
        promo_savings_cents: 800,
        line_total_cents: 1200,
        promo: null,
        promo_id: null,
        promo_discount_bps: null,
        promo_end_at_ms: null,
        promo_remaining_qty: null,
        promo_qty_limit: null,
        promo_available_units: null,
      },
    ],
    changed_lines: [],
    issues: [],
    give_value_cents: 33,
    receive_value_cents: 1200,
    promo_savings_cents: 800,
    required_topup_cents: 1167,
    excess_give_value_cents: 0,
    give_exceeds_receive: false,
    wallet_vault_cents: 100_000,
    vault_balance_after_cents: 98_833,
    shortfall_cents: 0,
    give_item_count: 1,
    receive_item_count: 1,
    ...overrides,
  }
}

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return (
    <QueryClientProvider client={client}>
      <ToastProvider>{children}</ToastProvider>
    </QueryClientProvider>
  )
}

describe('useShopTrade', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('debounces previews, cancels stale responses and snapshots clean expectations', async () => {
    vi.useFakeTimers()
    const first = deferred<ShopTradePreview>()
    const second = deferred<ShopTradePreview>()
    hoisted.shopPreview
      .mockImplementationOnce(() => first.promise)
      .mockImplementationOnce(() => second.promise)

    const { result } = renderHook(() => useShopTrade(), { wrapper })

    act(() => {
      result.current.setGive({ instances: [], stacks: [{ sku: 'give_stack', qty: 1 }] })
      result.current.setStackQty('recv_stack', 1, 3, 1200)
    })
    expect(result.current.previewLoading).toBe(true)
    expect(hoisted.shopPreview).not.toHaveBeenCalled()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(220)
    })
    expect(hoisted.shopPreview).toHaveBeenCalledTimes(1)
    const firstBody = hoisted.shopPreview.mock.calls[0]?.[0]
    expect(firstBody).toMatchObject({
      give_instances: [],
      give_stacks: [{ sku: 'give_stack', qty: 1 }],
      receive_items: [{ sku: 'recv_stack', qty: 1, expected_unit_price_cents: 1200 }],
    })
    expect(firstBody.expected_give_value_cents).toBeUndefined()

    // Change quantity before the first preview resolves: new key cancels the old request.
    act(() => {
      result.current.setStackQty('recv_stack', 2, 3, 1200)
    })
    await act(async () => {
      await vi.advanceTimersByTimeAsync(220)
    })
    expect(hoisted.shopPreview).toHaveBeenCalledTimes(2)
    const secondBody = hoisted.shopPreview.mock.calls[1]?.[0]
    expect(secondBody.receive_items).toEqual([
      { sku: 'recv_stack', qty: 2, expected_unit_price_cents: 1200 },
    ])

    await act(async () => {
      second.resolve(
        preview({
          receive_lines: [
            {
              ...preview().receive_lines[0]!,
              qty: 2,
              line_total_cents: 2400,
              promo_savings_cents: 1600,
            },
          ],
          receive_value_cents: 2400,
          promo_savings_cents: 1600,
          required_topup_cents: 2367,
          vault_balance_after_cents: 97_633,
          receive_item_count: 2,
        }),
      )
      await Promise.resolve()
    })
    expect(result.current.preview?.receive_value_cents).toBe(2400)
    expect(result.current.requestBody).toMatchObject({
      expected_give_value_cents: 33,
      expected_receive_value_cents: 2400,
      expected_topup_cents: 2367,
    })

    // The stale first response must not overwrite the fresh preview.
    await act(async () => {
      first.resolve(preview({ receive_value_cents: 1200, required_topup_cents: 1167 }))
      await Promise.resolve()
    })
    expect(result.current.preview?.receive_value_cents).toBe(2400)
    expect(result.current.requestBody?.expected_receive_value_cents).toBe(2400)
  })
})
