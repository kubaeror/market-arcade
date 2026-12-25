import { describe, expect, it } from 'vitest'

import type { InventoryItem } from '../api/types'
import {
  normalizeSelectableInventory,
  setSelectionStackQty,
  toggleSelectionInstance,
} from './items'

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

describe('normalizeSelectableInventory', () => {
  it('excludes non-tradable items and keeps tradable stacks merged and instances selectable', () => {
    const stackA = item({
      kind: 'stack',
      id: 'stk_a',
      instance_id: null,
      stack_id: 'stk_a',
      sku: 'sticker-34_stack',
      qty: 2,
      tradable: true,
    })
    const stackB = item({
      kind: 'stack',
      id: 'stk_b',
      instance_id: null,
      stack_id: 'stk_b',
      sku: 'sticker-34_stack',
      qty: 3,
    })
    const key = item({
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      qty: 5,
      tradable: false,
    })
    const medal = item({
      id: 'inst_medal',
      instance_id: 'inst_medal',
      sku: 'service_medal_2024',
      tradable: false,
    })
    const instance = item({ id: 'inst_ok', instance_id: 'inst_ok', sku: 'skin-ok' })

    const normalized = normalizeSelectableInventory([stackA, stackB, key, medal, instance])
    expect(normalized.map((entry) => entry.id)).toEqual(['stk_a', 'inst_ok'])
    expect(normalized[0].qty).toBe(5)
    expect(normalized.some((entry) => entry.sku.startsWith('key-'))).toBe(false)
    expect(normalized.some((entry) => entry.sku.startsWith('service_medal'))).toBe(false)
  })
})

describe('selection helpers', () => {
  it('keeps selection toggles pure for tradable fixtures', () => {
    const initial = { instances: [], stacks: [] }
    const added = toggleSelectionInstance(initial, 'inst_1')
    expect(added.instances).toEqual(['inst_1'])
    expect(toggleSelectionInstance(added, 'inst_1').instances).toEqual([])
    expect(setSelectionStackQty(initial, 'sticker-34_stack', 4, 3).stacks).toEqual([
      { sku: 'sticker-34_stack', qty: 3 },
    ])
  })
})
