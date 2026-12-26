import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { buildInventoryTiles } from '../../lib/inventory'
import { InventoryTileGrid } from './InventoryTiles'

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
    edition: 'stattrak',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    sticker_previews: [
      {
        slot: 0,
        sticker_sku: 'sticker-34_stack',
        name: 'Sticker | Banana',
        image: 'sticker-34.png',
        value_cents: 33,
      },
    ],
    sticker_slots: 5,
    sticker_slots_free: 5,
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
    acquired_at_ms: 1_766_210_000_000,
    source: 'vault',
    locker_id: null,
    effective_locker_id: 'locker_1',
    tags: [],
    provenance_eligible: false,
    certificate: null,
    provenance_premium_bps: 0,
    item_type: 'skin',
    container_type: null,
    is_container: false,
    container_key_sku: null,
    container_keys_owned: null,
    container_opens_available: null,
    container_ev_per_open_cents: null,
    promo_purchase: false,
    ...overrides,
  }
}

describe('InventoryTileGrid shared SkinCard', () => {
  it('shows five-slot sticker dots on eligible skins and omits slot summaries on knives', () => {
    const skinned = item({
      stickers: [
        {
          slot: 0,
          sticker_sku: 'sticker-34_stack',
          applied_at_ms: 1_766_210_000_000,
          cost_basis_cents: 33,
        },
      ],
      sticker_slots: 5,
      sticker_slots_free: 4,
    })
    const { unmount } = render(
      <InventoryTileGrid
        tiles={buildInventoryTiles([skinned], false)}
        layout="grid"
        selectMode={false}
        selectedIds={new Set()}
        onToggleEntry={vi.fn()}
        onToggleTile={vi.fn()}
        onOpenEntry={vi.fn()}
        worldTimeMs={1_766_210_000_000}
      />,
    )
    expect(screen.getByText('1/5')).toBeInTheDocument()
    expect(screen.queryByText(/\/4/)).not.toBeInTheDocument()
    unmount()

    const knife = item({
      sku: 'skin-karambit-doppler_fn_normal',
      base_id: 'skin-karambit-doppler',
      name: '★ Karambit | Doppler',
      base_name: '★ Karambit | Doppler',
      category: 'knives',
      category_name: 'Knives',
      stickers: [],
      sticker_previews: [],
      sticker_slots: 0,
      sticker_slots_free: 0,
    })
    render(
      <InventoryTileGrid
        tiles={buildInventoryTiles([knife], false)}
        layout="grid"
        selectMode={false}
        selectedIds={new Set()}
        onToggleEntry={vi.fn()}
        onToggleTile={vi.fn()}
        onOpenEntry={vi.fn()}
        worldTimeMs={1_766_210_000_000}
      />,
    )
    expect(screen.queryByText('No stickers')).not.toBeInTheDocument()
    expect(screen.queryByText(/0\/0|free sticker/i)).not.toBeInTheDocument()
  })

  it('renders stackables without float/wear and shows bold ×N, promo marker and category line', async () => {
    const user = userEvent.setup()
    const onToggleEntry = vi.fn()
    const onOpenEntry = vi.fn()
    const stack = item({
      kind: 'stack',
      id: 'stk_1',
      instance_id: null,
      stack_id: 'stk_1',
      sku: 'charm-1_stack',
      name: 'Charm | Test',
      category: 'charms',
      category_name: 'Charms',
      rarity: 'rarity_rare',
      rarity_name: 'High Grade',
      qty: 7,
      float_micro: null,
      wear: null,
      wear_name: null,
      edition: null,
      stickers: [],
      sticker_previews: [],
      value_cents: 700,
      unit_value_cents: 100,
      pnl_cents: -50,
      item_type: 'charm',
      promo_purchase: true,
    })
    const tiles = buildInventoryTiles([stack], true)
    render(
      <InventoryTileGrid
        tiles={tiles}
        layout="grid"
        selectMode
        selectedIds={new Set()}
        onToggleEntry={onToggleEntry}
        onToggleTile={vi.fn()}
        onOpenEntry={onOpenEntry}
        worldTimeMs={1_766_210_000_000}
      />,
    )
    const tile = screen.getByTestId('inventory-tile')
    expect(tile).toHaveAttribute('data-sku', 'charm-1_stack')
    expect(screen.getByText('×7')).toBeInTheDocument()
    expect(screen.getByText('Charms · Charm')).toBeInTheDocument()
    expect(screen.getByText('Promo purchase')).toBeInTheDocument()
    expect(screen.queryByText(/0\.0000/)).not.toBeInTheDocument()
    expect(screen.getByText('Unit FVM / stack value')).toBeInTheDocument()
    expect(screen.getByText(/-?\$0\.50/)).toBeInTheDocument()
    await user.click(screen.getByRole('checkbox', { name: 'Select Charm | Test' }))
    expect(onToggleEntry).toHaveBeenCalledWith(stack)
    await user.click(screen.getByRole('button', { name: /Open Charm \| Test details/ }))
    expect(onOpenEntry).toHaveBeenCalledWith(stack)
  })

  it('renders unique instances with ST variant line, sticker row, lock countdown and P/L', () => {
    const now = 1_766_210_000_000
    const locked = item({
      locked: true,
      lock_kind: 'purchase',
      unlock_at_ms: now + 30 * 60_000,
      status: 'locked',
    })
    const tiles = buildInventoryTiles([locked], true)
    render(
      <InventoryTileGrid
        tiles={tiles}
        layout="grid"
        selectMode
        selectedIds={new Set(['inst_1'])}
        onToggleEntry={vi.fn()}
        onToggleTile={vi.fn()}
        onOpenEntry={vi.fn()}
        worldTimeMs={now}
      />,
    )
    expect(screen.getByText('ST / FT / 0.1235')).toBeInTheDocument()
    expect(screen.getByTitle('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getAllByText(/Locked/).length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText(/P\/L/)).toBeInTheDocument()
    const tile = screen.getByTestId('inventory-tile')
    expect(tile).toHaveTextContent('+$2.00')
    expect(tile.textContent).not.toContain('++')
    expect(screen.getByRole('checkbox', { name: 'Select AK-47 | Redline' })).toBeChecked()
    expect(screen.getByRole('button', { name: /Open AK-47 \| Redline details/ })).toBeEnabled()
  })

  it('renders list layout as a compact horizontal SkinCard row with fixed-width image', () => {
    const a = item({ id: 'inst_a', instance_id: 'inst_a', name: 'Skin A', sku: 'skin-a' })
    const b = item({ id: 'inst_b', instance_id: 'inst_b', name: 'Skin B', sku: 'skin-b' })
    const tiles = buildInventoryTiles([a, b], true)
    const { container } = render(
      <InventoryTileGrid
        tiles={tiles}
        layout="list"
        selectMode={false}
        selectedIds={new Set()}
        onToggleEntry={vi.fn()}
        onToggleTile={vi.fn()}
        onOpenEntry={vi.fn()}
        worldTimeMs={1_766_210_000_000}
      />,
    )
    const rows = container.querySelectorAll('[data-testid="inventory-tile"]')
    expect(rows).toHaveLength(2)
    for (const row of rows) {
      expect(row).toHaveAttribute('data-layout', 'list')
      expect(row.className).not.toContain('sm:flex-row')
      const divs = Array.from(row.querySelectorAll('div'))
      expect(divs.some((node) => node.classList.contains('w-[112px]'))).toBe(true)
      expect(divs.some((node) => node.classList.contains('aspect-[4/3]'))).toBe(true)
    }
    expect(container.querySelector('[data-testid="inventory-tiles"]')?.className).toContain(
      'grid-cols-1',
    )
  })

  it('labels non-tradable key stacks and preserves quantity, value and P/L display', () => {
    const key = item({
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      name: 'CS20 Case Key',
      base_name: 'CS20 Case Key',
      category: 'keys',
      category_name: 'Keys',
      qty: 5,
      float_micro: null,
      wear: null,
      wear_name: null,
      edition: null,
      stickers: [],
      sticker_previews: [],
      value_cents: 1_000,
      unit_value_cents: 200,
      pnl_cents: -50,
      item_type: 'key',
      tradable: false,
    })
    const tiles = buildInventoryTiles([key], true)
    render(
      <InventoryTileGrid
        tiles={tiles}
        layout="grid"
        selectMode={false}
        selectedIds={new Set()}
        onToggleEntry={vi.fn()}
        onToggleTile={vi.fn()}
        onOpenEntry={vi.fn()}
        worldTimeMs={1_766_210_000_000}
      />,
    )
    expect(screen.getAllByText('Not tradable')).toHaveLength(1)
    expect(screen.getAllByTitle(/Keys, collectibles and souvenir-only stickers are not tradable/)).toHaveLength(1)
    expect(screen.getByText('×5')).toBeInTheDocument()
    expect(screen.getByText(/\$10\.00/)).toBeInTheDocument()
    expect(screen.getByText(/-?\$0\.50/)).toBeInTheDocument()
  })

  it('preserves multi-select callbacks across several tiles', async () => {
    const user = userEvent.setup()
    const onToggleEntry = vi.fn()
    const a = item({ id: 'inst_a', instance_id: 'inst_a', name: 'Skin A', sku: 'skin-a' })
    const b = item({ id: 'inst_b', instance_id: 'inst_b', name: 'Skin B', sku: 'skin-b' })
    const tiles = buildInventoryTiles([a, b], true)
    render(
      <InventoryTileGrid
        tiles={tiles}
        layout="grid"
        selectMode
        selectedIds={new Set(['inst_a'])}
        onToggleEntry={onToggleEntry}
        onToggleTile={vi.fn()}
        onOpenEntry={vi.fn()}
        worldTimeMs={1_766_210_000_000}
      />,
    )
    const boxes = screen.getAllByRole('checkbox')
    expect(boxes).toHaveLength(2)
    expect(boxes[0]).toBeChecked()
    expect(boxes[1]).not.toBeChecked()
    await user.click(boxes[1])
    expect(onToggleEntry).toHaveBeenCalledWith(b)
  })
})
