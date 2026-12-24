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
