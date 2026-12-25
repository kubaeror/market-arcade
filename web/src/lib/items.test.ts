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


describe('per-platform lock selection', () => {
  const now = 1_766_210_000_000
  const unlock = now + 60_000
  it('keeps Market-only locked items selectable on Platform 2 and hides Vault/Trade locks/listings', () => {
    const marketLocked = item({
      id: 'inst_market',
      instance_id: 'inst_market',
      sku: 'skin-market',
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    const nonMarketLocked = item({
      id: 'inst_vault',
      instance_id: 'inst_vault',
      sku: 'skin-vault',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    const legacyLocked = item({ id: 'inst_legacy', instance_id: 'inst_legacy', sku: 'skin-legacy', locked: true, unlock_at_ms: unlock, status: 'locked' })
    const listed = item({ id: 'inst_listed', instance_id: 'inst_listed', sku: 'skin-listed', status: 'listed' })
    const normalized = normalizeSelectableInventory([
      marketLocked,
      nonMarketLocked,
      legacyLocked,
      listed,
    ])
    expect(normalized.map((entry) => entry.id)).toEqual(['inst_market'])
  })

  it('treats expired Vault/Trade locks as available when world time is passed', () => {
    const expired = item({
      id: 'inst_expired',
      instance_id: 'inst_expired',
      sku: 'skin-expired',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: now - 1_000,
      status: 'locked',
    })
    expect(normalizeSelectableInventory([expired], now).map((entry) => entry.id)).toEqual([
      'inst_expired',
    ])
  })

  it('merges market-lock metadata across stack lots like the server aggregation', () => {
    const unlockedLot = item({
      kind: 'stack',
      id: 'stk_a',
      instance_id: null,
      stack_id: 'stk_a',
      sku: 'sticker-34_stack',
      qty: 2,
      locked_market: false,
      locked_non_market: false,
    })
    const marketLockedLot = item({
      kind: 'stack',
      id: 'stk_b',
      instance_id: null,
      stack_id: 'stk_b',
      sku: 'sticker-34_stack',
      qty: 3,
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      lock_kind: 'trade',
      unlock_at_ms: now + 120_000,
      status: 'locked',
    })
    const normalized = normalizeSelectableInventory([unlockedLot, marketLockedLot], now)
    expect(normalized).toHaveLength(1)
    expect(normalized[0]).toMatchObject({
      qty: 5,
      locked: true,
      locked_market: true,
      lock_scope: 'market',
      lock_kind: 'trade',
      unlock_at_ms: now + 120_000,
    })
  })
})
