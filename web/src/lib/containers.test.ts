import { describe, expect, it } from 'vitest'

import type { ContainerOutcome, InventoryItem } from '../api/types'
import {
  buildContainerOpenRequest,
  clampContainerOpenQty,
  containerOpenMax,
  containerPossibleOpens,
  containerTileFromStacks,
  groupContainerTiles,
  isHitOutcome,
} from './containers'

function stackItem(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'stack',
    id: 'stk_1',
    instance_id: null,
    stack_id: 'stk_1',
    sku: 'crate-4669_stack',
    base_id: 'crate-4669',
    name: 'CS20 Case',
    base_name: 'CS20 Case',
    image: 'crate-4669.png',
    category: 'cases_capsules',
    category_name: 'Cases & Capsules',
    rarity: 'rarity_common',
    rarity_name: 'Base Grade',
    rarity_color: '#b0c3d9',
    collection: null,
    collection_name: null,
    qty: 4,
    float_micro: null,
    wear: null,
    wear_name: null,
    edition: null,
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 400,
    unit_cost_cents: 100,
    value_cents: 400,
    unit_value_cents: 100,
    pnl_cents: 0,
    acquired_at_ms: 1,
    source: 'container',
    locker_id: null,
    effective_locker_id: 'locker_1',
    tags: [],
    provenance_eligible: false,
    item_type: 'container',
    container_type: 'case',
    is_container: true,
    container_key_sku: 'key-cs20_stack',
    container_keys_owned: 2,
    container_opens_available: 2,
    container_ev_per_open_cents: 150,
    ...overrides,
  }
}

describe('container constraints', () => {
  it('bounds openable containers by containers, matching keys and bulk cap', () => {
    expect(containerPossibleOpens(10, 3, true)).toBe(3)
    expect(containerPossibleOpens(10, 3, false)).toBe(10)
    expect(containerOpenMax(10, 3, true, 50)).toBe(3)
    expect(containerOpenMax(10, 99, true, 50)).toBe(10)
    expect(containerOpenMax(120, 200, true, 50)).toBe(50)
    expect(containerOpenMax(120, 200, true, 10)).toBe(10)
    expect(containerOpenMax(4, 0, true)).toBe(0)
  })

  it('clamps open quantity and builds requests per action mode', () => {
    expect(clampContainerOpenQty(0, 5)).toBe(1)
    expect(clampContainerOpenQty(9, 5)).toBe(5)
    expect(clampContainerOpenQty(3, 0)).toBe(0)
    expect(buildContainerOpenRequest('crate-1_stack', 'one', 8, 5)).toEqual({
      sku: 'crate-1_stack',
      qty: 1,
      all_possible: false,
    })
    expect(buildContainerOpenRequest('crate-1_stack', 'n', 9, 5)).toEqual({
      sku: 'crate-1_stack',
      qty: 5,
      all_possible: false,
    })
    expect(buildContainerOpenRequest('crate-1_stack', 'n', 99, 10)).toEqual({
      sku: 'crate-1_stack',
      qty: 10,
      all_possible: false,
    })
    expect(buildContainerOpenRequest('crate-1_stack', 'all', 2, 5)).toEqual({
      sku: 'crate-1_stack',
      qty: null,
      all_possible: true,
    })
    expect(buildContainerOpenRequest('crate-1_stack', 'keyless', 2, 5)).toEqual({
      sku: 'crate-1_stack',
      qty: null,
      all_possible: true,
    })
  })
})

describe('container tiles and hits', () => {
  it('aggregates stacks by SKU with key and openable counts', () => {
    const tiles = containerTileFromStacks([
      stackItem(),
      stackItem({ id: 'stk_2', stack_id: 'stk_2', qty: 3, container_keys_owned: 2, container_opens_available: 2 }),
      stackItem({
        id: 'stk_3',
        sku: 'crate-4090_stack',
        base_id: 'crate-4090',
        name: 'Enfu Sticker Capsule',
        qty: 2,
        container_type: 'sticker_capsule',
        container_key_sku: null,
        container_keys_owned: null,
        container_opens_available: 2,
        container_ev_per_open_cents: 50,
      }),
    ])
    expect(tiles).toHaveLength(2)
    const caseTile = tiles.find((tile) => tile.sku === 'crate-4669_stack')!
    expect(caseTile.qty).toBe(7)
    expect(caseTile.keysOwned).toBe(2)
    expect(caseTile.requiresKey).toBe(true)
    expect(caseTile.opensAvailable).toBe(2)
    expect(caseTile.stackIds).toEqual(['stk_1', 'stk_2'])
    const capsuleTile = tiles.find((tile) => tile.sku === 'crate-4090_stack')!
    expect(capsuleTile.requiresKey).toBe(false)
    expect(capsuleTile.opensAvailable).toBe(2)

    const groups = groupContainerTiles(tiles)
    expect(groups.map((group) => group.label)).toEqual(['Weapon Cases', 'Sticker Capsules'])
  })

  it('marks big pulls and threshold hits', () => {
    const base: ContainerOutcome = {
      sku: 'skin-x',
      base_id: 'skin-x',
      rarity: 'rarity_ancient_weapon',
      group: 'rarity_ancient_weapon',
      is_rare_special: false,
      instance_id: 'inst_1',
      stack_id: null,
      float_micro: 10,
      wear: 'fn',
      edition: 'normal',
      pattern_seed: 1,
      pattern_label: null,
      stat_trak: false,
      estimated_value_cents: 10_000,
      cost_basis_cents: 100,
      big_pull: false,
    }
    expect(isHitOutcome(base, 50_000)).toBe(false)
    expect(isHitOutcome({ ...base, estimated_value_cents: 60_000 }, 50_000)).toBe(true)
    expect(isHitOutcome({ ...base, big_pull: true }, 50_000)).toBe(true)
  })
})
