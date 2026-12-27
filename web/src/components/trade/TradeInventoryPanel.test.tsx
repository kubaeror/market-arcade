import { useState } from 'react'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import type { ItemSelection } from '../../lib/items'
import { TradeInventoryPanel } from './TradeInventoryPanel'

function item(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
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
    value_cents: 1_200,
    unit_value_cents: 1_200,
    pnl_cents: 200,
    acquired_at_ms: 1,
    source: 'vault',
    locker_id: null,
    effective_locker_id: 'locker_1',
    tags: [],
    provenance_eligible: false,
    ...overrides,
  }
}

describe('TradeInventoryPanel', () => {
  it('excludes non-tradable inventory from selectable trade cards and explains the filter', () => {
    const tradable = item({ id: 'inst_ok', instance_id: 'inst_ok', name: 'AK-47 | Tradable' })
    const key = item({
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      name: 'CS20 Case Key',
      qty: 4,
      tradable: false,
    })
    render(
      <MemoryRouter>
        <TradeInventoryPanel
          items={[tradable, key]}
          selection={{ instances: [], stacks: [] }}
          onChange={vi.fn()}
          worldTimeMs={1_766_210_000_000}
        />
      </MemoryRouter>,
    )
    expect(screen.getByRole('note')).toHaveTextContent(/1 non-tradable item hidden/i)
    expect(screen.getByText('AK-47 | Tradable')).toBeInTheDocument()
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()
    expect(screen.getAllByTestId('trade-item-card')).toHaveLength(1)
  })
})


describe('TradeInventoryPanel stack quantities', () => {
  it('selects the whole available stack by default, shows selected qty and clears on click', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const stack = item({
      kind: 'stack',
      id: 'stk_1',
      instance_id: null,
      stack_id: 'stk_1',
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      qty: 5,
    })
    const renderPanel = (selection: { instances: string[]; stacks: Array<{ sku: string; qty: number }> }) =>
      render(
        <MemoryRouter>
          <TradeInventoryPanel
            items={[stack]}
            selection={selection}
            onChange={onChange}
            worldTimeMs={1_000_000}
          />
        </MemoryRouter>,
      )
    const { rerender } = renderPanel({ instances: [], stacks: [] })
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana/ }))
    expect(onChange).toHaveBeenLastCalledWith({
      instances: [],
      stacks: [{ sku: 'sticker-34_stack', qty: 5 }],
    })

    const selected = { instances: [], stacks: [{ sku: 'sticker-34_stack', qty: 5 }] }
    rerender(
      <MemoryRouter>
        <TradeInventoryPanel
          items={[stack]}
          selection={selected}
          onChange={onChange}
          worldTimeMs={1_000_000}
        />
      </MemoryRouter>,
    )
    expect(screen.getByLabelText('Sticker | Banana quantity')).toHaveValue('5')
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 5 of 5')
    await user.click(screen.getByRole('button', { name: /Decrease sticker \| banana quantity/i }))
    expect(onChange).toHaveBeenLastCalledWith({
      instances: [],
      stacks: [{ sku: 'sticker-34_stack', qty: 4 }],
    })
    onChange.mockClear()
    const toggle = screen.getByTestId('trade-item-card').querySelector('button[aria-pressed]') as HTMLElement
    await user.click(toggle)
    expect(onChange).toHaveBeenLastCalledWith({ instances: [], stacks: [] })
  })

  it('clamps a selected stack quantity when available stock drops after refetch', () => {
    const onChange = vi.fn()
    const stack = item({
      kind: 'stack',
      id: 'stk_1',
      instance_id: null,
      stack_id: 'stk_1',
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      qty: 5,
    })
    const selection = { instances: [], stacks: [{ sku: 'sticker-34_stack', qty: 5 }] }
    const { rerender } = render(
      <MemoryRouter>
        <TradeInventoryPanel
          items={[stack]}
          selection={selection}
          onChange={onChange}
          worldTimeMs={1_000_000}
        />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 5 of 5')

    rerender(
      <MemoryRouter>
        <TradeInventoryPanel
          items={[{ ...stack, qty: 2 }]}
          selection={selection}
          onChange={onChange}
          worldTimeMs={1_000_000}
        />
      </MemoryRouter>,
    )
    expect(onChange).toHaveBeenLastCalledWith({
      instances: [],
      stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
    })
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 2 of 2')

    onChange.mockClear()
    rerender(
      <MemoryRouter>
        <TradeInventoryPanel
          items={[{ ...stack, qty: 0 }]}
          selection={{ instances: [], stacks: [{ sku: 'sticker-34_stack', qty: 2 }] }}
          onChange={onChange}
          worldTimeMs={1_000_000}
        />
      </MemoryRouter>,
    )
    expect(onChange).toHaveBeenLastCalledWith({ instances: [], stacks: [] })
  })

  it('selects all visible stacks at their full available quantities', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const stackA = item({
      kind: 'stack',
      id: 'stk_a',
      instance_id: null,
      stack_id: 'stk_a',
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      qty: 5,
    })
    const stackB = item({
      kind: 'stack',
      id: 'stk_b',
      instance_id: null,
      stack_id: 'stk_b',
      sku: 'sticker-35_stack',
      name: 'Sticker | Apple',
      qty: 2,
    })
    function ControlledStacks() {
      const [selection, setSelection] = useState<ItemSelection>({ instances: [], stacks: [] })
      return (
        <MemoryRouter>
          <TradeInventoryPanel
            items={[stackA, stackB]}
            selection={selection}
            onChange={(next) => {
              setSelection(next)
              onChange(next)
            }}
            worldTimeMs={1_000_000}
          />
        </MemoryRouter>
      )
    }
    render(<ControlledStacks />)
    expect(screen.getByRole('button', { name: 'Select all' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: 'Select all' }))
    expect(onChange).toHaveBeenLastCalledWith({
      instances: [],
      stacks: [
        { sku: 'sticker-34_stack', qty: 5 },
        { sku: 'sticker-35_stack', qty: 2 },
      ],
    })
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('7 selected')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('$84.00')
    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(onChange).toHaveBeenLastCalledWith({ instances: [], stacks: [] })
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
  })
})

describe('TradeInventoryPanel platform lock matrix', () => {
  const now = 1_766_210_000_000
  const unlock = now + 42 * 60_000
  it('keeps Market-only locks selectable while Vault/Trade and legacy locks are disabled with copy', async () => {
    const user = userEvent.setup()
    const marketLocked = item({
      id: 'inst_market',
      instance_id: 'inst_market',
      sku: 'skin-market',
      name: 'AK-47 | Market Locked',
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    const vaultLocked = item({
      id: 'inst_vault',
      instance_id: 'inst_vault',
      sku: 'skin-vault',
      name: 'AK-47 | Vault Locked',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    const legacyLocked = item({
      id: 'inst_legacy',
      instance_id: 'inst_legacy',
      sku: 'skin-legacy',
      name: 'AK-47 | Legacy Locked',
      locked: true,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    render(
      <MemoryRouter>
        <TradeInventoryPanel
          items={[marketLocked, vaultLocked, legacyLocked]}
          selection={{ instances: [], stacks: [] }}
          onChange={vi.fn()}
          worldTimeMs={now}
        />
      </MemoryRouter>,
    )
    expect(
      screen.getByRole('button', { name: /AK-47 \| Market Locked/ }),
    ).toBeEnabled()
    expect(
      screen.getByRole('button', { name: /AK-47 \| Vault Locked/ }),
    ).toBeDisabled()
    expect(
      screen.getByRole('button', { name: /AK-47 \| Legacy Locked/ }),
    ).toBeDisabled()
    expect(screen.getByText('Locked on Market · 42 min')).toBeInTheDocument()
    expect(screen.getByText('Locked on Vault/Trade · 42 min')).toBeInTheDocument()
    expect(screen.getByText('Locked · 42 min')).toBeInTheDocument()

    await user.selectOptions(
      screen.getByLabelText('Filter inventory status'),
      'locked',
    )
    expect(screen.getByText('AK-47 | Vault Locked')).toBeInTheDocument()
    expect(screen.getByText('AK-47 | Legacy Locked')).toBeInTheDocument()
    expect(screen.queryByText('AK-47 | Market Locked')).not.toBeInTheDocument()

    await user.selectOptions(
      screen.getByLabelText('Filter inventory status'),
      'available',
    )
    expect(screen.getByText('AK-47 | Market Locked')).toBeInTheDocument()
    expect(screen.queryByText('AK-47 | Vault Locked')).not.toBeInTheDocument()
  })

  it('merges market-lock metadata across available stack lots sharing a SKU', () => {
    const now = 1_766_210_000_000
    const unlockedLot = item({
      kind: 'stack',
      id: 'stk_a',
      instance_id: null,
      stack_id: 'stk_a',
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      qty: 2,
      locked: false,
      locked_market: false,
      locked_non_market: false,
    })
    const lockedLot = item({
      kind: 'stack',
      id: 'stk_b',
      instance_id: null,
      stack_id: 'stk_b',
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      qty: 3,
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      lock_kind: 'trade',
      unlock_at_ms: now + 42 * 60_000,
      status: 'locked',
    })
    render(
      <MemoryRouter>
        <TradeInventoryPanel
          items={[unlockedLot, lockedLot]}
          selection={{ instances: [], stacks: [] }}
          onChange={vi.fn()}
          worldTimeMs={now}
        />
      </MemoryRouter>,
    )
    expect(screen.getAllByTestId('trade-item-card')).toHaveLength(1)
    expect(screen.getByText('Locked on Market · 42 min')).toBeInTheDocument()
    expect(screen.getByTestId('trade-item-card')).toHaveTextContent('×5')
  })
})

describe('TradeInventoryPanel grouped unique instances', () => {
  const now = 1_766_210_000_000
  const uniques = Array.from({ length: 40 }, (_, index) =>
    item({
      id: `inst_${index}`,
      instance_id: `inst_${index}`,
      sku: 'skin-ak-redline_ft_normal',
      name: 'AK-47 | Redline (Field-Tested)',
      float_micro: 100_000 + index,
      unit_value_cents: 1_000 + index,
      value_cents: 1_000 + index,
    }),
  )

  function Harness({
    items,
    initial = { instances: [], stacks: [] },
    onSelection,
  }: {
    items: InventoryItem[]
    initial?: ItemSelection
    onSelection?: (selection: ItemSelection) => void
  }) {
    const [selection, setSelection] = useState<ItemSelection>(initial)
    return (
      <MemoryRouter>
        <TradeInventoryPanel
          items={items}
          selection={selection}
          onChange={(next) => {
            setSelection(next)
            onSelection?.(next)
          }}
          worldTimeMs={now}
        />
      </MemoryRouter>
    )
  }

  it('renders 40 identical unique instances as one group card with ×40 and expanded checkboxes', async () => {
    const user = userEvent.setup()
    render(<Harness items={uniques} />)
    expect(screen.getAllByTestId('trade-item-card')).toHaveLength(1)
    expect(screen.getAllByTestId('trade-group-card')).toHaveLength(1)
    expect(screen.getByTestId('trade-item-card')).toHaveTextContent('AK-47 | Redline (Field-Tested)')
    expect(screen.getByTestId('trade-item-card')).toHaveTextContent('×40')
    expect(screen.queryByText(/skin-ak-redline|inst_0/)).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Show 40 instances/i }))
    expect(screen.getAllByTestId('trade-group-instance-row')).toHaveLength(40)
    expect(screen.getAllByRole('checkbox')).toHaveLength(40)
    expect(screen.getByRole('button', { name: /Hide 40 instances/i })).toHaveAttribute(
      'aria-expanded',
      'true',
    )
  })

  it('selects the whole group on card click and partial stepper sends exact cheapest ids', async () => {
    const user = userEvent.setup()
    const selections: ItemSelection[] = []
    render(<Harness items={uniques} onSelection={(selection) => selections.push(selection)} />)

    await user.click(screen.getByRole('button', { name: /Add.*AK-47 \| Redline/ }))
    expect(selections[selections.length - 1]?.instances).toHaveLength(40)
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 40 of 40')

    const qtyInput = screen.getByLabelText('AK-47 | Redline (Field-Tested) quantity')
    await user.clear(qtyInput)
    await user.type(qtyInput, '2')
    const last = selections[selections.length - 1]
    expect(last?.instances.slice().sort()).toEqual(['inst_0', 'inst_1'])
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 2 of 40')

    // Expanded manual override toggles a concrete instance while preserving the rest.
    await user.click(screen.getByRole('button', { name: /Show 40 instances/i }))
    const row = screen
      .getAllByTestId('trade-group-instance-row')
      .find((entry) => entry.getAttribute('data-instance-id') === 'inst_5')
    await user.click(within(row as HTMLElement).getByRole('checkbox'))
    const afterManual = selections[selections.length - 1]
    expect(afterManual?.instances.slice().sort()).toEqual(['inst_0', 'inst_1', 'inst_5'])
  })

  it('sends exact instance ids for select all and clears grouped selections', async () => {
    const user = userEvent.setup()
    const selections: ItemSelection[] = []
    render(<Harness items={uniques} onSelection={(selection) => selections.push(selection)} />)
    await user.click(screen.getByRole('button', { name: 'Select all' }))
    expect(selections[selections.length - 1]?.instances).toHaveLength(40)
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 40 of 40')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('40 selected')

    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(selections[selections.length - 1]).toEqual({ instances: [], stacks: [] })
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
  })

  it('uses Select all visible when search or status filter is active and excludes blocked items', async () => {
    const user = userEvent.setup()
    const selections: ItemSelection[] = []
    const locked = item({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      sku: 'skin-ak-redline_ft_normal',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: now + 3_600_000,
      status: 'locked',
    })
    render(
      <Harness
        items={[...uniques.slice(0, 2), locked]}
        onSelection={(selection) => selections.push(selection)}
      />,
    )
    await user.type(screen.getByLabelText('Search your inventory'), 'Redline')
    const selectVisible = screen.getByRole('button', { name: 'Select all visible' })
    expect(selectVisible).toBeEnabled()
    await user.click(selectVisible)
    const last = selections[selections.length - 1]
    expect(last?.instances.slice().sort()).toEqual(['inst_0', 'inst_1'])
    expect(last?.instances).not.toContain('inst_locked')

    await user.clear(screen.getByLabelText('Search your inventory'))
    await user.selectOptions(screen.getByLabelText('Filter inventory status'), 'locked')
    expect(screen.getByRole('button', { name: 'Select all visible' })).toBeDisabled()
  })
})
