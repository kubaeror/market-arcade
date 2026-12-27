import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem, WantedAdView } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { WantedFulfillModal } from './WantedFulfillModal'

const hoisted = vi.hoisted(() => ({
  matches: [] as Array<{
    kind: 'stack' | 'instance'
    sku: string
    instance_id?: string | null
    qty: number
  }>,
  inventory: [] as InventoryItem[],
  inventoryLoading: false,
  inventoryError: null as unknown,
}))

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

const stickerItem = {
  kind: 'stack',
  id: 'stk_sticker',
  instance_id: null,
  stack_id: 'stk_sticker',
  sku: 'sticker-34_stack',
  name: 'Sticker | Banana',
  base_name: 'Sticker | Banana',
  qty: 2,
  locked: false,
  status: 'available',
  tradable: true,
} as unknown as InventoryItem

vi.mock('../../hooks/venueQueries', () => ({
  useWantedMatches: () => ({
    data: {
      matches: hoisted.matches,
      total_units: hoisted.matches.reduce((sum, match) => sum + match.qty, 0),
    },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: hoisted.inventoryLoading ? undefined : { items: hoisted.inventory },
    isLoading: hoisted.inventoryLoading,
    isError: Boolean(hoisted.inventoryError),
    error: hoisted.inventoryError,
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

function renderModal() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <WantedFulfillModal ad={ad} open onClose={vi.fn()} />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('WantedFulfillModal tradability guard', () => {
  it('renders resolved catalog names in the modal title and criteria chips', () => {
    hoisted.matches = [{ kind: 'stack', sku: 'sticker-34_stack', instance_id: null, qty: 2 }]
    hoisted.inventory = [stickerItem]
    hoisted.inventoryLoading = false
    hoisted.inventoryError = null
    const adWithNames = {
      ...ad,
      title: '',
      criteria: { sku: 'crate-4669_stack', required_sticker_sku: 'sticker-34_stack' },
      sku_display_name: 'CS20 Case',
      required_sticker_display_name: 'Sticker | Banana',
    } as unknown as WantedAdView
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <WantedFulfillModal ad={adWithNames} open onClose={vi.fn()} />
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByRole('heading', { name: /CS20 Case/ })).toBeInTheDocument()
    expect(screen.getByText('SKU: CS20 Case')).toBeInTheDocument()
    expect(screen.getByText('Sticker: Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText(/Container #4669/)).not.toBeInTheDocument()
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
  })

  it('does not preselect or display non-tradable matching inventory', () => {
    hoisted.matches = [{ kind: 'stack', sku: 'key-cs20_stack', instance_id: null, qty: 3 }]
    hoisted.inventory = [keyItem]
    hoisted.inventoryLoading = false
    hoisted.inventoryError = null
    renderModal()
    expect(screen.getByText('No matching items')).toBeInTheDocument()
    expect(screen.getByText(/non-tradable/i)).toBeInTheDocument()
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Fulfill ad' })).toBeDisabled()
  })

  it('disables submit while inventory is loading and fails closed on missing items', async () => {
    hoisted.matches = [{ kind: 'stack', sku: 'sticker-34_stack', instance_id: null, qty: 2 }]
    hoisted.inventory = []
    hoisted.inventoryLoading = true
    hoisted.inventoryError = null
    const { rerender } = renderModal()
    expect(screen.getByText(/Scanning your inventory for matches/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Fulfill ad' })).toBeDisabled()

    hoisted.inventoryLoading = false
    // Inventory loaded but the matching SKU is missing: fail closed.
    rerender(
      <QueryClientProvider
        client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
      >
        <ToastProvider>
          <WantedFulfillModal ad={ad} open onClose={vi.fn()} />
        </ToastProvider>
      </QueryClientProvider>,
    )
    await waitFor(() => expect(screen.getByText('No matching items')).toBeInTheDocument())
    expect(screen.queryByText('Sticker | Banana')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Fulfill ad' })).toBeDisabled()
  })

  it('offers Select all and Clear within the remaining cap, hides non-tradables and reports count/payout', async () => {
    const user = userEvent.setup()
    const instanceA = {
      ...stickerItem,
      kind: 'instance',
      id: 'inst_a',
      instance_id: 'inst_a',
      stack_id: null,
      sku: 'skin-ak-redline_ft_normal',
      name: 'AK-47 | Redline',
      qty: 1,
      unit_value_cents: 1_500,
      value_cents: 1_500,
    } as unknown as InventoryItem
    const instanceB = {
      ...instanceA,
      id: 'inst_b',
      instance_id: 'inst_b',
      name: 'AK-47 | Redline (second)',
      float_micro: 150_000,
    } as unknown as InventoryItem
    hoisted.matches = [
      { kind: 'instance', sku: 'skin-ak-redline_ft_normal', instance_id: 'inst_a', qty: 1 },
      { kind: 'stack', sku: 'sticker-34_stack', instance_id: null, qty: 3 },
      { kind: 'instance', sku: 'skin-ak-redline_ft_normal', instance_id: 'inst_b', qty: 1 },
      { kind: 'stack', sku: 'key-cs20_stack', instance_id: null, qty: 2 },
    ]
    hoisted.inventory = [instanceA, stickerItem, instanceB, { ...keyItem, qty: 2, tradable: false }]
    hoisted.inventoryLoading = false
    hoisted.inventoryError = null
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
    const clear = await screen.findByRole('button', { name: 'Clear' })
    const selectAll = screen.getByRole('button', { name: 'Select all' })
    expect(selectAll).toBeEnabled()
    expect(clear).toBeEnabled()
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('3 selected')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('$3.00')
    expect(screen.getByRole('button', { name: 'Fulfill 3 units' })).toBeEnabled()

    await user.click(clear)
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('0 selected')
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Fulfill ad' })).toBeDisabled()

    await user.click(selectAll)
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('3 selected')
    expect(screen.getByRole('button', { name: 'Fulfill 3 units' })).toBeEnabled()
    expect(screen.getByText('2 non-tradable units hidden')).toBeInTheDocument()
  })

  it('disables Select all when no tradable matches exist', () => {
    hoisted.matches = [{ kind: 'stack', sku: 'key-cs20_stack', instance_id: null, qty: 2 }]
    hoisted.inventory = [keyItem]
    hoisted.inventoryLoading = false
    hoisted.inventoryError = null
    renderModal()
    expect(screen.getByRole('button', { name: 'Select all' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
  })

  it('counts hidden non-tradable match units and prunes selections once inventory changes', async () => {
    hoisted.matches = [
      { kind: 'stack', sku: 'sticker-34_stack', instance_id: null, qty: 2 },
      { kind: 'stack', sku: 'key-cs20_stack', instance_id: null, qty: 2 },
    ]
    hoisted.inventory = [stickerItem, { ...keyItem, qty: 2, tradable: true }]
    hoisted.inventoryLoading = false
    hoisted.inventoryError = null
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <WantedFulfillModal ad={{ ...ad, remaining: 4 }} open onClose={vi.fn()} />
        </ToastProvider>
      </QueryClientProvider>,
    )
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Fulfill 4 units' })).toBeEnabled(),
    )

    hoisted.inventory = [stickerItem, { ...keyItem, qty: 2, tradable: false }]
    rerender(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <WantedFulfillModal ad={{ ...ad, remaining: 4 }} open onClose={vi.fn()} />
        </ToastProvider>
      </QueryClientProvider>,
    )
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Fulfill 2 units' })).toBeEnabled(),
    )
    expect(screen.getByText('2 non-tradable units hidden')).toBeInTheDocument()
    expect(screen.getByText(/Selected 2 \/ 4/)).toBeInTheDocument()
  })
})
