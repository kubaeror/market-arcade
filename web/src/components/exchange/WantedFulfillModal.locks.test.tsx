import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem, WantedAdView } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { WantedFulfillModal } from './WantedFulfillModal'

vi.mock('../../hooks/venueQueries', () => ({
  useWantedMatches: () => ({
    data: {
      matches: [{ kind: 'instance', instance_id: 'inst_lock', sku: 'skin-ak-redline_ft_normal', qty: 1 }],
      total_units: 1,
    },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

const item: InventoryItem = {
  kind: 'instance',
  id: 'inst_lock',
  instance_id: 'inst_lock',
  stack_id: null,
  sku: 'skin-ak-redline_ft_normal',
  base_id: 'skin-ak-redline',
  name: 'AK-47 | Redline',
  base_name: 'AK-47 | Redline',
  image: 'skin-ak.png',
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
  locked: true,
  lock_scope: 'market',
  locked_market: true,
  locked_non_market: false,
  lock_kind: 'purchase',
  unlock_at_ms: 1_766_210_060_000,
  escrow_order_id: null,
  status: 'locked',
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
  tradable: true,
}

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: { items: [item] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

const ad = {
  id: 'wanted_lock',
  title: 'Buy Redline',
  criteria: { sku: 'skin-ak-redline_ft_normal' },
  remaining: 1,
  quantity: 1,
  price_per_unit_cents: 2_000,
  partial_fill: true,
  status: 'open',
} as unknown as WantedAdView

describe('WantedFulfillModal platform locks', () => {
  it('keeps Market-only locked matches selectable on Platform 2 and shows the platform badge', () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <WantedFulfillModal ad={ad} open onClose={vi.fn()} />
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByText('Locked on Market')).toBeInTheDocument()
    expect(screen.getByLabelText(/Locked on Market until/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Fulfill 1 unit/ })).toBeEnabled()
  })
})
