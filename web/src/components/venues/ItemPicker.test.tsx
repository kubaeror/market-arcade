import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { ItemPicker } from './ItemPicker'

const instance: InventoryItem = {
  kind: 'instance',
  id: 'inst_1',
  instance_id: 'inst_1',
  stack_id: null,
  sku: 'skin-ak47-redline_fac',
  base_id: 'skin-ak47-redline',
  name: 'AK-47 | Redline',
  base_name: 'AK-47 | Redline',
  image: 'skin-ak47-redline.png',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_classified',
  rarity_name: 'Classified',
  rarity_color: '#d32ce6',
  collection: null,
  collection_name: null,
  qty: 1,
  float_micro: 67_300,
  wear: 'fn',
  wear_name: 'Factory New',
  edition: 'normal',
  pattern_label: null,
  pattern_tier: null,
  stickers: [],
  sticker_previews: [],
  locked: false,
  lock_kind: null,
  unlock_at_ms: null,
  escrow_order_id: null,
  status: 'available',
  cost_basis_cents: 1_000,
  unit_cost_cents: 1_000,
  value_cents: 1_500,
  unit_value_cents: 1_500,
  pnl_cents: 500,
  acquired_at_ms: 0,
  source: 'reward',
  locker_id: null,
  effective_locker_id: null,
  tags: [],
  provenance_eligible: false,
}

const stack: InventoryItem = {
  ...instance,
  kind: 'stack',
  id: 'stk_1',
  instance_id: null,
  stack_id: 'stk_1',
  sku: 'sticker-34_stack',
  base_id: 'sticker-34',
  name: 'Sticker | Banana',
  base_name: 'Sticker | Banana',
  image: 'sticker-34.png',
  rarity_color: '#b0c3d9',
  rarity_name: 'Consumer Grade',
  qty: 5,
  float_micro: null,
  wear: null,
  wear_name: null,
  edition: null,
  unit_cost_cents: 33,
  unit_value_cents: 33,
  cost_basis_cents: 165,
  value_cents: 165,
  pnl_cents: 0,
}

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

describe('ItemPicker', () => {
  it('renders shared ItemRow rows and toggles instances and stack quantities', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <ItemPicker
        items={[instance, stack]}
        selection={{ instances: [], stacks: [] }}
        onChange={onChange}
      />,
    )
    expect(screen.getAllByTestId('item-row')).toHaveLength(2)
    await user.click(screen.getByRole('button', { name: 'Add AK-47 | Redline' }))
    expect(onChange).toHaveBeenLastCalledWith({ instances: ['inst_1'], stacks: [] })

    const input = screen.getByLabelText('Sticker | Banana quantity')
    await user.clear(input)
    await user.type(input, '3')
    await user.tab()
    expect(onChange).toHaveBeenLastCalledWith({
      instances: [],
      stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
    })
  })

  it('shows an inline empty state with clear-search action when filtered out', async () => {
    const user = userEvent.setup()
    render(
      <ItemPicker items={[stack]} selection={{ instances: [], stacks: [] }} onChange={vi.fn()} />,
    )
    await user.type(screen.getByPlaceholderText('Search your inventory…'), 'zzz')
    expect(screen.getByText(/No items match/)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Reset search' }))
    expect(screen.getByTestId('item-row')).toBeInTheDocument()
  })
})

describe('ItemPicker tradability guard', () => {
  it('filters out non-tradable items, explains why and never selects them', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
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
      <ItemPicker
        items={[tradable, key]}
        selection={{ instances: [], stacks: [] }}
        onChange={onChange}
      />,
    )

    expect(screen.getByRole('note')).toHaveTextContent(/1 non-tradable item hidden/i)
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()
    expect(screen.getByText('AK-47 | Tradable')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Add AK-47 \| Tradable/ }))
    expect(onChange).toHaveBeenCalledWith({ instances: ['inst_ok'], stacks: [] })
  })

  it('shows an explanatory empty state when only non-tradable items exist', () => {
    const medal = item({
      id: 'inst_medal',
      instance_id: 'inst_medal',
      sku: 'service_medal_2024',
      name: 'Service Medal',
      tradable: false,
    })
    render(
      <ItemPicker
        items={[medal]}
        selection={{ instances: [], stacks: [] }}
        onChange={vi.fn()}
      />,
    )
    expect(screen.getByText('No tradable items available')).toBeInTheDocument()
    expect(screen.queryByText('Service Medal')).not.toBeInTheDocument()
  })

  it('prioritizes the non-tradable reason over disabledReason when only non-tradables are hidden', () => {
    const key = item({
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      name: 'CS20 Case Key',
      qty: 2,
      tradable: false,
    })
    render(
      <ItemPicker
        items={[key]}
        selection={{ instances: [], stacks: [] }}
        onChange={vi.fn()}
        disabledReason="Wait for Vault/Trade locks to expire first."
      />,
    )
    expect(screen.getByText('No tradable items available')).toBeInTheDocument()
    expect(screen.getByText(/Keys, collectibles and souvenir-only stickers are not tradable/)).toBeInTheDocument()
    expect(screen.queryByText(/Wait for Vault\/Trade locks/)).not.toBeInTheDocument()
  })

  it('treats expired cached locks as inert when worldTimeMs is supplied', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const now = 1_766_210_000_000
    const expired = item({
      id: 'inst_expired',
      instance_id: 'inst_expired',
      name: 'AK-47 | Expired Lock',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: now - 1_000,
      status: 'locked',
    })
    render(
      <ItemPicker
        items={[expired]}
        selection={{ instances: [], stacks: [] }}
        onChange={onChange}
        worldTimeMs={now}
      />,
    )
    expect(screen.queryByText(/Locked/)).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Add AK-47 | Expired Lock' }))
    expect(onChange).toHaveBeenLastCalledWith({ instances: ['inst_expired'], stacks: [] })
  })
})


describe('ItemPicker per-platform lock copy', () => {
  it('keeps Market-only locked items selectable with an informational badge', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const marketLocked: InventoryItem = {
      ...instance,
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: 1_766_210_000_000 + 42 * 60_000,
      status: 'locked',
    }
    render(
      <ItemPicker
        items={[marketLocked]}
        selection={{ instances: [], stacks: [] }}
        onChange={onChange}
      />,
    )
    expect(screen.getByText('Locked on Market')).toBeInTheDocument()
    expect(screen.getByLabelText(/Locked on Market until/)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Add AK-47 | Redline' }))
    expect(onChange).toHaveBeenLastCalledWith({ instances: ['inst_1'], stacks: [] })
  })
})
