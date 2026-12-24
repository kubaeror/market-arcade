import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { ItemPicker } from './ItemPicker'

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
})
