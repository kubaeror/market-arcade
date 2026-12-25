import { render, screen, fireEvent } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { TradeUpSlots } from './TradeUpSlots'

function makeItem(overrides: Partial<InventoryItem> = {}): InventoryItem {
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

describe('TradeUpSlots', () => {
  it('renders 10 slots for standard contracts and 5 slots for Covert contracts', () => {
    const onRemove = vi.fn()
    const { rerender } = render(
      <MemoryRouter>
        <TradeUpSlots slotCount={10} selected={[]} onRemove={onRemove} />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('tradeup-slots')).toHaveAttribute('data-slot-count', '10')
    expect(screen.getAllByTestId('tradeup-slot')).toHaveLength(10)
    expect(screen.getAllByTestId('tradeup-slot').every((slot) => slot.dataset.filled === 'false')).toBe(true)

    rerender(
      <MemoryRouter>
        <TradeUpSlots slotCount={5} selected={[]} onRemove={onRemove} />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('tradeup-slots')).toHaveAttribute('data-slot-count', '5')
    expect(screen.getAllByTestId('tradeup-slot')).toHaveLength(5)
  })

  it('shows selected inputs in slots and removes by slot index', () => {
    const onRemove = vi.fn()
    const selected = [
      makeItem(),
      makeItem({ id: 'inst_2', instance_id: 'inst_2', name: 'M4A1-S | Printstream', float_micro: 250_000 }),
    ]
    render(
      <MemoryRouter>
        <TradeUpSlots slotCount={5} selected={selected} onRemove={onRemove} />
      </MemoryRouter>,
    )
    const slots = screen.getAllByTestId('tradeup-slot')
    expect(slots).toHaveLength(5)
    expect(slots[0]).toHaveAttribute('data-filled', 'true')
    expect(slots[1]).toHaveAttribute('data-filled', 'true')
    expect(slots[2]).toHaveAttribute('data-filled', 'false')
    expect(screen.getByText('M4A1-S | Printstream')).toBeInTheDocument()
    const mediaLink = screen.getByRole('link', { name: /Open AK-47 \| Redline in inventory/ })
    expect(mediaLink.className).toContain('focus-visible:outline-offset-[-2px]')
    expect(mediaLink.className).toContain('rounded-inner')

    fireEvent.click(screen.getByRole('button', { name: /Remove M4A1-S \| Printstream from slot 2/ }))
    expect(onRemove).toHaveBeenCalledWith(1)
  })
})
