import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { InventoryItem, InventoryResponse } from '../../api/types'
import { buildInventorySelectionPayload } from '../../lib/inventory'
import { InventoryPage } from './InventoryPage'

const NOW = 1_766_210_000_000

const hoisted = vi.hoisted(() => ({
  items: [] as InventoryItem[],
  actions: {
    detailEntry: null,
    setDetailEntry: vi.fn(),
    sellOpen: false,
    setSellOpen: vi.fn(),
    sellCandidates: [],
    sellInitial: [],
    moveOpen: false,
    setMoveOpen: vi.fn(),
    moveSources: [],
    stickerOpen: false,
    setStickerOpen: vi.fn(),
    stickerEntry: null,
    certifyOpen: false,
    setCertifyOpen: vi.fn(),
    certifyEntry: null,
    bulkListOpen: false,
    setBulkListOpen: vi.fn(),
    bulkListEntries: [],
    cancelOpen: false,
    setCancelOpen: vi.fn(),
    cancelEntries: [],
    cancelling: false,
    basketBusy: false,
    openSell: vi.fn(),
    openMove: vi.fn(),
    openSellFromDrawer: vi.fn(),
    openMoveFromDrawer: vi.fn(),
    openStickerFromDrawer: vi.fn(),
    openCertifyFromDrawer: vi.fn(),
    applyStickerScrape: vi.fn(),
    sellToMarket: vi.fn(),
    addToBasket: vi.fn(),
    openBulkList: vi.fn(),
    confirmCancelOrders: vi.fn(),
    openCancelOrders: vi.fn(),
  },
}))

vi.mock('../../hooks/queries', () => ({
  useBootstrap: () => ({ data: { categories: [] } }),
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => NOW,
}))

vi.mock('../../hooks/useDebouncedValue', () => ({
  useDebouncedValue: <T,>(value: T) => value,
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: {
      items: hoisted.items,
      total: hoisted.items.length,
      lockers: [],
      groups: [],
    } as unknown as InventoryResponse,
    isLoading: false,
    isError: false,
    isFetching: false,
    error: null,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/useInventoryActions', () => ({
  useInventoryActions: () => hoisted.actions,
}))

vi.mock('../../components/inventory/Lockers', () => ({
  LockerSidebar: () => null,
}))

vi.mock('../../components/inventory/InventoryModals', () => ({
  InventoryModals: () => null,
}))

function item(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_a',
    instance_id: 'inst_a',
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
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 1_000,
    unit_cost_cents: 1_000,
    value_cents: 1_000,
    unit_value_cents: 1_000,
    pnl_cents: 0,
    acquired_at_ms: 1,
    source: 'vault',
    locker_id: null,
    effective_locker_id: 'locker_1',
    tags: [],
    provenance_eligible: false,
    certificate: null,
    provenance_premium_bps: 0,
    item_type: 'skin',
    ...overrides,
  }
}

const instA = item({ id: 'inst_a', instance_id: 'inst_a', value_cents: 1_000, unit_value_cents: 1_000, float_micro: 100_000 })
const instB = item({ id: 'inst_b', instance_id: 'inst_b', value_cents: 1_200, unit_value_cents: 1_200, float_micro: 250_000 })
const instC = item({ id: 'inst_c', instance_id: 'inst_c', value_cents: 1_500, unit_value_cents: 1_500, float_micro: 450_000 })
const crateStack = item({
  kind: 'stack',
  id: 'stk_1',
  instance_id: null,
  stack_id: 'stk_1',
  sku: 'crate-4669_stack',
  base_id: 'crate-4669',
  name: 'CS20 Case',
  base_name: 'CS20 Case',
  category: 'cases_capsules',
  category_name: 'Cases & Capsules',
  qty: 4,
  float_micro: null,
  wear: null,
  wear_name: null,
  edition: null,
  value_cents: 400,
  unit_value_cents: 100,
  item_type: 'container',
  is_container: true,
  container_opens_available: 2,
})

function renderPage() {
  return render(
    <MemoryRouter initialEntries={['/inventory']}>
      <InventoryPage />
    </MemoryRouter>,
  )
}

async function enterSelectMode(user: ReturnType<typeof userEvent.setup>) {
  const button = screen.getByRole('button', { name: 'Select' })
  await user.click(button)
  expect(screen.getByRole('button', { name: /Selecting/ })).toHaveAttribute('aria-pressed', 'true')
  expect(screen.getByText(/Multi-select mode/)).toBeInTheDocument()
}

describe('InventoryPage group quantity selection and bulk actions', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    hoisted.items = []
  })

  it('supports accessible bulk keyboard shortcuts for select all, clear, list and move', async () => {
    const user = userEvent.setup()
    hoisted.items = [instA, crateStack]
    renderPage()
    await enterSelectMode(user)

    fireEvent.keyDown(window, { key: 'a', ctrlKey: true })
    let bulkBar = screen.getByTestId('inventory-bulk-bar')
    expect(bulkBar).toHaveTextContent(/2\s*entries/i)
    expect(hoisted.actions.openBulkList).not.toHaveBeenCalled()

    fireEvent.keyDown(window, { key: 'Escape' })
    bulkBar = screen.getByTestId('inventory-bulk-bar')
    expect(bulkBar).toHaveTextContent(/Multi-select mode/)
    expect(screen.getByRole('button', { name: /Selecting/ })).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    fireEvent.keyDown(window, { key: 'a', ctrlKey: true })
    fireEvent.keyDown(window, { key: 'l', altKey: true })
    expect(hoisted.actions.openBulkList).toHaveBeenCalledTimes(1)
    expect(
      (hoisted.actions.openBulkList.mock.calls[0][0] as InventoryItem[]).map((item) => item.id),
    ).toEqual(['inst_a', 'stk_1'])

    fireEvent.keyDown(window, { key: 'm', altKey: true })
    expect(hoisted.actions.openMove).toHaveBeenCalledTimes(1)

    fireEvent.keyDown(window, { key: 'Escape' })
    fireEvent.keyDown(window, { key: 'Escape' })
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Select' })).toHaveAttribute(
        'aria-pressed',
        'false',
      ),
    )
  })

  it('shows N identical uniques as ×N, updates selection/value with the stepper and lists the selected subset', async () => {
    const user = userEvent.setup()
    hoisted.items = [instA, instB, instC]
    renderPage()

    expect(screen.getAllByText('×3').length).toBeGreaterThanOrEqual(1)
    await enterSelectMode(user)

    const stepper = screen.getByTestId('bundle-select-stepper')
    expect(stepper).toHaveTextContent('Select 0 of 3')
    await user.click(screen.getByRole('button', { name: 'Select more AK-47 | Redline instances' }))
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('Select 1 of 3')
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('$15.00 selected')
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/1\s*entry/i)
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent('$15.00')

    await user.click(screen.getByRole('button', { name: 'Select more AK-47 | Redline instances' }))
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('Select 2 of 3')
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('$27.00 selected')
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/2\s*entries/i)
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent('$27.00')

    await user.click(screen.getByRole('button', { name: 'List on Market' }))
    expect(hoisted.actions.openBulkList).toHaveBeenCalledTimes(1)
    const selected = hoisted.actions.openBulkList.mock.calls[0][0] as InventoryItem[]
    expect(selected.map((entry) => entry.id)).toEqual(['inst_b', 'inst_c'])
  })

  it('expands a bundle to pick a specific instance and sends exact instance ids and stack quantities', async () => {
    const user = userEvent.setup()
    hoisted.items = [instA, instB, instC, crateStack]
    renderPage()
    await enterSelectMode(user)

    const tiles = screen.getAllByTestId('inventory-tile')
    const bundleTile = tiles[0]
    await user.click(within(bundleTile).getByRole('button', { name: /Show 3 instances/ }))
    const rows = within(bundleTile).getAllByTestId('bundle-instance-row')
    expect(rows).toHaveLength(3)
    await user.click(within(rows[0]).getByRole('checkbox'))
    expect(within(bundleTile).getByTestId('bundle-select-stepper')).toHaveTextContent('Select 1 of 3')
    expect(within(bundleTile).getByTestId('bundle-select-stepper')).toHaveTextContent('$10.00 selected')

    const stackTile = tiles[1]
    await user.click(within(stackTile).getByRole('checkbox', { name: 'Select CS20 Case' }))
    const bulkBar = screen.getByTestId('inventory-bulk-bar')
    expect(bulkBar).toHaveTextContent(/2\s*entries/i)
    expect(bulkBar).toHaveTextContent(/5\s*units/i)
    expect(bulkBar).toHaveTextContent('$14.00')

    await user.click(within(bulkBar).getByRole('button', { name: 'Sell to VAULT730' }))
    expect(hoisted.actions.openSell).toHaveBeenCalledTimes(1)
    const selected = hoisted.actions.openSell.mock.calls[0][0] as InventoryItem[]
    expect(selected.map((entry) => entry.id)).toEqual(['inst_a', 'stk_1'])
    expect(buildInventorySelectionPayload(selected)).toEqual({
      instanceIds: ['inst_a'],
      stacks: [{ stackId: 'stk_1', sku: 'crate-4669_stack', qty: 4 }],
      stackLines: [{ sku: 'crate-4669_stack', qty: 4 }],
    })
  })

  it('disables quick actions and the group stepper for locked/non-tradable selections', async () => {
    const user = userEvent.setup()
    const locked = item({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: NOW + 60_000,
      status: 'locked',
      value_cents: 2_000,
      unit_value_cents: 2_000,
    })
    const key = item({
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      base_id: 'key-cs20',
      name: 'CS20 Case Key',
      base_name: 'CS20 Case Key',
      category: 'keys',
      category_name: 'Keys',
      qty: 2,
      float_micro: null,
      wear: null,
      wear_name: null,
      edition: null,
      value_cents: 200,
      unit_value_cents: 100,
      tradable: false,
      item_type: 'key',
    })
    hoisted.items = [locked, key]
    renderPage()
    await enterSelectMode(user)

    const tiles = screen.getAllByTestId('inventory-tile')
    await user.click(within(tiles[0]).getByRole('checkbox', { name: 'Select AK-47 | Redline' }))
    await user.click(within(tiles[1]).getByRole('checkbox', { name: 'Select CS20 Case Key' }))

    const bulkBar = screen.getByTestId('inventory-bulk-bar')
    expect(bulkBar).toHaveTextContent(/2\s*entries/i)
    for (const label of ['Sell to Market', 'Sell to VAULT730', 'List on Market']) {
      expect(within(bulkBar).getByRole('button', { name: label })).toBeDisabled()
    }
    expect(within(bulkBar).getByRole('button', { name: 'Move to locker' })).toBeEnabled()
    expect(within(bulkBar).getByText(/Keys, collectibles and souvenir-only stickers are not tradable/)).toBeInTheDocument()
  })

  it('persists selection across group, sort and filter changes', async () => {
    const user = userEvent.setup()
    hoisted.items = [instA, instB, crateStack]
    renderPage()
    await enterSelectMode(user)

    await user.click(screen.getByRole('button', { name: 'Select more AK-47 | Redline instances' }))
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('Select 1 of 2')
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/\$12\.00/)

    await user.selectOptions(screen.getByLabelText('Sort inventory'), 'name')
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/1\s*entry/i)
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/\$12\.00/)

    await user.selectOptions(screen.getByLabelText('Group inventory'), 'none')
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/1\s*entry/i)
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/\$12\.00/)
    const checkedBoxes = screen.getAllByRole('checkbox', { checked: true })
    expect(checkedBoxes).toHaveLength(1)

    await user.selectOptions(screen.getByLabelText('Group inventory'), 'stack')
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('Select 1 of 2')
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/1\s*entry/i)

    await user.type(screen.getByPlaceholderText('Search inventory by name, base or SKU…'), 'AK')
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/1\s*entry/i)
    expect(screen.getByTestId('inventory-bulk-bar')).toHaveTextContent(/\$12\.00/)
  })
})
