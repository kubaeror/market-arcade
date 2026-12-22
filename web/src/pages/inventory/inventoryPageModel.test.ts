import { describe, expect, it } from 'vitest'

import type { InventoryItem, InventoryResponse } from '../../api/types'
import { DEFAULT_INVENTORY_FILTERS } from '../../lib/inventoryFilters'
import {
  buildGroupedSections,
  buildInventorySummary,
  buildUngroupedTiles,
  hasActiveInventoryFilters,
} from './inventoryPageModel'

function item(overrides: Partial<InventoryItem>): InventoryItem {
  return {
    id: 'i1',
    kind: 'instance',
    sku: 'sku-1',
    name: 'Item 1',
    qty: 1,
    value_cents: 1000,
    unit_value_cents: 1000,
    cost_basis_cents: 700,
    pnl_cents: 300,
    unit_cost_cents: 700,
    locked: false,
    status: 'available',
    ...overrides,
  } as InventoryItem
}

describe('inventoryPageModel', () => {
  it('uses server summary totals unless smart chips filter the list', () => {
    const entries = [item({ id: 'a', value_cents: 1000, cost_basis_cents: 700 })]
    const data = {
      items: entries,
      total_value_cents: 2500,
      total_pnl_cents: 500,
      total_cost_basis_cents: 2000,
      total_units: 4,
      instance_count: 2,
      stack_count: 1,
    } as InventoryResponse

    const unfiltered = buildInventorySummary(data, entries, 0)
    expect(unfiltered.totalValueCents).toBe(2500)
    expect(unfiltered.totalPnlCents).toBe(500)
    expect(unfiltered.totalCostCents).toBe(2000)
    expect(unfiltered.totalUnits).toBe(4)

    const chipped = buildInventorySummary(data, entries, 1)
    expect(chipped.totalValueCents).toBe(1000)
    expect(chipped.totalPnlCents).toBe(300)
    expect(chipped.totalCostCents).toBe(700)
  })

  it('keeps only groups with visible entries and skips grouping for stack/none modes', () => {
    const visible = item({ id: 'a' })
    const data = {
      items: [visible],
      groups: [
        { key: 'g1', label: 'Visible', items: [visible, item({ id: 'hidden' })] },
        { key: 'g2', label: 'Hidden', items: [item({ id: 'hidden' })] },
      ],
    } as InventoryResponse

    expect(buildGroupedSections(data, [visible], 'category')).toEqual([
      { key: 'g1', label: 'Visible', entries: [visible] },
    ])
    expect(buildGroupedSections(data, [visible], 'stack')).toEqual([])
    expect(buildGroupedSections(data, [visible], 'none')).toEqual([])
  })

  it('builds ungrouped tiles only for stack/none groupings', () => {
    const entries = [item({ id: 'a' })]
    expect(buildUngroupedTiles(entries, 'stack')).toHaveLength(1)
    expect(buildUngroupedTiles(entries, 'none')).toHaveLength(1)
    expect(buildUngroupedTiles(entries, 'category')).toEqual([])
  })

  it('detects active filters from chips and filter fields', () => {
    expect(hasActiveInventoryFilters(DEFAULT_INVENTORY_FILTERS)).toBe(false)
    expect(hasActiveInventoryFilters({ ...DEFAULT_INVENTORY_FILTERS, search: 'knife' })).toBe(true)
    expect(hasActiveInventoryFilters({ ...DEFAULT_INVENTORY_FILTERS, hasStickers: true })).toBe(true)
    expect(
      hasActiveInventoryFilters({
        ...DEFAULT_INVENTORY_FILTERS,
        chips: ['locked'],
      }),
    ).toBe(true)
  })
})
