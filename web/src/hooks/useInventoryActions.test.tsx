import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, screen } from '@testing-library/react'
import type { ReactNode } from 'react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it } from 'vitest'

import type { InventoryItem } from '../api/types'
import { BasketProvider } from '../context/BasketContext'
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
