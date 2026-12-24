import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem, WantedAdView } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { WantedFulfillModal } from './WantedFulfillModal'

const keyItem = {
  kind: 'stack',
  id: 'stk_key',
  instance_id: null,
  stack_id: 'stk_key',
  sku: 'key-cs20_stack',
  name: 'CS20 Case Key',
  base_name: 'CS20 Case Key',
  qty: 3,
  locked: false,
  status: 'available',
  tradable: false,
} as unknown as InventoryItem

vi.mock('../../hooks/venueQueries', () => ({
  useWantedMatches: () => ({
    data: {
      matches: [{ kind: 'stack', sku: 'key-cs20_stack', instance_id: null, qty: 3 }],
      total_units: 3,
    },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: { items: [keyItem] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

const ad = {
  id: 'wanted_1',
  title: 'Key buyer',
  criteria: { sku: 'key-cs20_stack' },
  remaining: 3,
  quantity: 3,
  price_per_unit_cents: 100,
  partial_fill: true,
  status: 'open',
} as unknown as WantedAdView

describe('WantedFulfillModal tradability guard', () => {
  it('does not preselect or display non-tradable matching inventory', () => {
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
    expect(screen.getByText('No matching items')).toBeInTheDocument()
    expect(screen.getByText(/non-tradable/i)).toBeInTheDocument()
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Fulfill ad' })).toBeDisabled()
  })
})
