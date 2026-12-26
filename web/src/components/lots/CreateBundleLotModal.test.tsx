import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { CreateBundleLotModal } from './CreateBundleLotModal'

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

function item(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'stack',
    id: 'stk_1',
    instance_id: null,
    stack_id: 'stk_1',
    sku: 'sticker-34_stack',
    base_id: 'sticker-34',
    name: 'Sticker | Banana',
    base_name: 'Sticker | Banana',
    image: 'sticker.png',
    category: 'stickers',
    category_name: 'Stickers',
    rarity: 'rarity_common',
    rarity_name: 'Consumer Grade',
    rarity_color: '#b0c3d9',
    collection: null,
    collection_name: null,
    qty: 2,
    float_micro: null,
    wear: null,
    wear_name: null,
    edition: null,
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 60,
    unit_cost_cents: 30,
    value_cents: 66,
    unit_value_cents: 33,
    pnl_cents: 6,
    acquired_at_ms: 1,
    source: 'vault',
    locker_id: null,
    effective_locker_id: null,
    tags: [],
    provenance_eligible: false,
    ...overrides,
  }
}

function renderModal() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <CreateBundleLotModal open onClose={vi.fn()} />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('CreateBundleLotModal non-tradable inventory', () => {
  it('surfaces the shared non-tradable excluded note and empty-state reason', () => {
    const sticker = item()
    const key = item({
      id: 'stk_key',
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      name: 'CS20 Case Key',
      base_name: 'CS20 Case Key',
      category: 'keys',
      category_name: 'Keys',
      tradable: false,
    })
    hoisted.items = [sticker, key]
    const { unmount } = renderModal()
    expect(screen.getByRole('note')).toHaveTextContent(/1 non-tradable item hidden/i)
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Select all' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    unmount()

    hoisted.items = [key]
    renderModal()
    expect(screen.getByText('No tradable items available')).toBeInTheDocument()
    expect(screen.getByText(/Keys, collectibles and souvenir-only stickers are not tradable/)).toBeInTheDocument()
    expect(screen.queryByText(/Wait for Vault\/Trade locks/)).not.toBeInTheDocument()
  })
})
