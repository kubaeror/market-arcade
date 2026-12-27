import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, screen, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../api/types'
import { BasketProvider } from '../context/BasketContext'
import { useBasket } from '../context/basket'
import { ToastProvider } from '../components/ui/ToastProvider'
import { useInventoryActions } from './useInventoryActions'

function entry(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'skin-ak-redline_ft_normal',
    base_id: 'skin-ak-redline',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'skin.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_mythical_weapon',
    rarity_name: 'Restricted',
    rarity_color: '#8847ff',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 123_456,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 1_000,
    unit_cost_cents: 1_000,
    value_cents: 1_200,
    unit_value_cents: 1_200,
    pnl_cents: 200,
    acquired_at_ms: 1,
    source: 'vault',
    locker_id: null,
    effective_locker_id: null,
    tags: [],
    provenance_eligible: false,
    ...overrides,
  }
}

describe('useInventoryActions toast titles', () => {
  it('distinguishes listed/escrowed items from Market-locked items', () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ToastProvider>
            <BasketProvider profileId="p_1">{children}</BasketProvider>
          </ToastProvider>
        </MemoryRouter>
      </QueryClientProvider>
    )
    const { result } = renderHook(() => useInventoryActions(), { wrapper })

    act(() => {
      result.current.sellToMarket([
        entry({ status: 'listed', escrow_order_id: 'ord_1' }),
      ])
    })
    expect(screen.getByText('Listed in open order')).toBeInTheDocument()

    act(() => {
      result.current.sellToMarket([
        entry({
          locked: true,
          lock_scope: 'market',
          locked_market: true,
          locked_non_market: false,
          unlock_at_ms: 1_766_210_060_000,
          status: 'locked',
        }),
      ])
    })
    expect(screen.getByText('Locked on Market')).toBeInTheDocument()
  })
})

function stackEntry(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return entry({
    kind: 'stack',
    id: 'stk_case',
    instance_id: null,
    stack_id: 'stk_case',
    sku: 'crate-4669_stack',
    base_id: 'crate-4669',
    name: 'CS20 Case',
    base_name: 'CS20 Case',
    qty: 4,
    float_micro: null,
    wear: null,
    wear_name: null,
    edition: null,
    value_cents: 800,
    unit_value_cents: 200,
    ...overrides,
  })
}

function wrapperWith(client: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ToastProvider>
            <BasketProvider profileId="p_1">{children}</BasketProvider>
          </ToastProvider>
        </MemoryRouter>
      </QueryClientProvider>
    )
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  window.localStorage.clear()
})

describe('useInventoryActions bulk Market listing', () => {
  it('opens the bulk listing modal for a multi-SKU selection instead of link-only state', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const { result } = renderHook(() => useInventoryActions(), { wrapper: wrapperWith(client) })
    const entries = [entry({ id: 'inst_a', instance_id: 'inst_a' }), stackEntry()]
    act(() => {
      result.current.openBulkList(entries)
    })
    expect(result.current.bulkListOpen).toBe(true)
    expect(result.current.bulkListEntries.map((item) => item.sku)).toEqual([
      'skin-ak-redline_ft_normal',
      'crate-4669_stack',
    ])
    act(() => {
      result.current.sellToMarket(entries)
    })
    expect(result.current.bulkListOpen).toBe(true)
  })

  it('adds one limit sell leg per selected SKU group with exact qty/ids', async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.includes('/api/market/items/skin-ak-redline_ft_normal')) {
        return {
          ok: true,
          status: 200,
          text: async () => JSON.stringify({ best_bid_cents: 1_200, reference_price_cents: 1_100 }),
        } as Response
      }
      if (url.includes('/api/market/items/crate-4669_stack')) {
        return {
          ok: true,
          status: 200,
          text: async () => JSON.stringify({ best_bid_cents: 150, reference_price_cents: 200 }),
        } as Response
      }
      return { ok: false, status: 404, text: async () => '{}' } as Response
    })
    vi.stubGlobal('fetch', fetchMock)
    window.localStorage.clear()
    const { result } = renderHook(
      () => ({ actions: useInventoryActions(), basket: useBasket() }),
      { wrapper: wrapperWith(client) },
    )
    await act(async () => {
      await result.current.actions.addToBasket([
        entry({ id: 'inst_a', instance_id: 'inst_a' }),
        entry({ id: 'inst_b', instance_id: 'inst_b' }),
        stackEntry(),
      ])
    })
    await waitFor(() => expect(result.current.basket.items).toHaveLength(2))
    expect(result.current.basket.items.map((item) => item.leg)).toEqual([
      {
        kind: 'limit',
        side: 'sell',
        sku: 'skin-ak-redline_ft_normal',
        price_cents: 1_200,
        qty: 2,
        instance_ids: ['inst_a', 'inst_b'],
      },
      {
        kind: 'limit',
        side: 'sell',
        sku: 'crate-4669_stack',
        price_cents: 150,
        qty: 4,
      },
    ])
  })
})
