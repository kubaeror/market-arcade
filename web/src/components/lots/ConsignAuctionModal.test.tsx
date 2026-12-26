import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { ConsignAuctionModal } from './ConsignAuctionModal'

const hoisted = vi.hoisted(() => ({
  items: [] as InventoryItem[],
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: { items: hoisted.items },
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  }),
}))

function uniqueItem(index: number): InventoryItem {
  return {
    kind: 'instance',
    id: `inst_${index}`,
    instance_id: `inst_${index}`,
    stack_id: null,
    sku: `skin-cap-${index}_fn_normal`,
    base_id: `skin-cap-${index}`,
    name: `Cap Skin ${index}`,
    base_name: `Cap Skin ${index}`,
    image: 'skin.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_classified',
    rarity_name: 'Classified',
    rarity_color: '#d32ce6',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 100_000 + index,
    wear: 'fn',
    wear_name: 'Factory New',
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
  }
}

describe('ConsignAuctionModal picker caps', () => {
  it('applies the 10-position auction cap to Select all and Clear resets it', async () => {
    const user = userEvent.setup()
    hoisted.items = Array.from({ length: 12 }, (_, index) => uniqueItem(index))
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <ConsignAuctionModal
            open
            onClose={vi.fn()}
            vaultBalanceCents={10_000}
            worldTimeMs={1_000_000}
          />
        </ToastProvider>
      </QueryClientProvider>,
    )

    expect(screen.getByRole('button', { name: 'Select all' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: 'Select all' }))
    expect(screen.getByText(/10 \/ 10 positions · 10 units/)).toBeInTheDocument()
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('10 selected')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('$120.00')
    expect(screen.queryByText(/Maximum 10 positions/)).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(screen.getByText(/0 \/ 10 positions · 0 units/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
  })
})
