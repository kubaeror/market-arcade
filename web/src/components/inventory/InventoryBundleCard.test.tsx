import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { buildInventoryTiles } from '../../lib/inventory'
import { InventoryBundleCard } from './InventoryBundleCard'

const NOW = 1_766_210_000_000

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

function renderCard(
  entries: InventoryItem[],
  {
    selectedIds = new Set<string>(),
    onSelectSubset = vi.fn(),
    onToggleEntry = vi.fn(),
    onToggleTile = vi.fn(),
    selectMode = true,
  }: {
    selectedIds?: Set<string>
    onSelectSubset?: (groupEntries: InventoryItem[], subset: InventoryItem[]) => void
    onToggleEntry?: (entry: InventoryItem) => void
    onToggleTile?: (tile: { entries: InventoryItem[] }) => void
    selectMode?: boolean
  } = {},
) {
  const tile = buildInventoryTiles(entries, false)[0]
  return render(
    <InventoryBundleCard
      tile={tile}
      layout="grid"
      selectMode={selectMode}
      selectedIds={selectedIds}
      onToggleEntry={onToggleEntry}
      onToggleTile={onToggleTile}
      onOpenEntry={vi.fn()}
      worldTimeMs={NOW}
      onSelectSubset={onSelectSubset}
    />,
  )
}

describe('InventoryBundleCard group quantity selection', () => {
  it('shows ×N, selected count/value and a stepper that picks deterministic sell-first instances', async () => {
    const user = userEvent.setup()
    const onSelectSubset = vi.fn()
    const first = renderCard([instA, instB, instC], { onSelectSubset })

    expect(screen.getAllByText('×3').length).toBeGreaterThanOrEqual(1)
    const stepper = screen.getByTestId('bundle-select-stepper')
    expect(stepper).toHaveTextContent('Select 0 of 3')
    expect(stepper).toHaveTextContent('$0.00 selected')

    await user.click(screen.getByRole('button', { name: 'Select more AK-47 | Redline instances' }))
    expect(onSelectSubset).toHaveBeenCalledTimes(1)
    expect(onSelectSubset.mock.calls[0][1].map((entry: InventoryItem) => entry.id)).toEqual(['inst_c'])

    first.unmount()
    onSelectSubset.mockClear()
    renderCard([instA, instB, instC], {
      selectedIds: new Set(['inst_c']),
      onSelectSubset,
    })
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('Select 1 of 3')
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('$15.00 selected')
    await user.click(screen.getByRole('button', { name: 'Select more AK-47 | Redline instances' }))
    expect(onSelectSubset.mock.calls[0][1].map((entry: InventoryItem) => entry.id)).toEqual([
      'inst_c',
      'inst_b',
    ])
  })

  it('expands instances and lets per-instance checkboxes override the default subset', async () => {
    const user = userEvent.setup()
    const onToggleEntry = vi.fn()
    renderCard([instA, instB, instC], {
      selectedIds: new Set(['inst_a']),
      onToggleEntry,
    })
    await user.click(screen.getByRole('button', { name: /Show 3 instances/ }))
    const rows = screen.getAllByTestId('bundle-instance-row')
    expect(rows).toHaveLength(3)
    expect(rows[0]).toHaveTextContent('0.1000')
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('Select 1 of 3')

    const pickB = within(rows[1]).getByRole('checkbox')
    await user.click(pickB)
    expect(onToggleEntry).toHaveBeenCalledWith(instB)
  })

  it('caps the stepper at eligible (unlocked/tradable) instances and keeps existing lock badges', async () => {
    const user = userEvent.setup()
    const onSelectSubset = vi.fn()
    const lockedHigh = item({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      value_cents: 5_000,
      unit_value_cents: 5_000,
      locked: true,
      lock_scope: 'non_market',
      locked_non_market: true,
      locked_market: false,
      unlock_at_ms: NOW + 60_000,
      status: 'locked',
    })
    const nonTradableHigh = item({
      id: 'inst_bad',
      instance_id: 'inst_bad',
      value_cents: 4_000,
      unit_value_cents: 4_000,
      tradable: false,
    })
    const first = renderCard([lockedHigh, nonTradableHigh, instA], { onSelectSubset })

    expect(screen.getByText(/1 locked\/listed/)).toBeInTheDocument()
    expect(screen.getByText(/1 not tradable/i)).toBeInTheDocument()
    const stepper = screen.getByTestId('bundle-select-stepper')
    expect(stepper).toHaveTextContent('Select 0 of 3')
    const more = screen.getByRole('button', { name: 'Select more AK-47 | Redline instances' })
    await user.click(more)
    expect(onSelectSubset.mock.calls[0][1].map((entry: InventoryItem) => entry.id)).toEqual(['inst_a'])

    first.unmount()
    renderCard([lockedHigh, nonTradableHigh, instA], {
      selectedIds: new Set(['inst_a']),
      onSelectSubset: vi.fn(),
    })
    expect(screen.getByTestId('bundle-select-stepper')).toHaveTextContent('Select 1 of 3')
    expect(screen.getByRole('button', { name: 'Select more AK-47 | Redline instances' })).toBeDisabled()
  })
})
