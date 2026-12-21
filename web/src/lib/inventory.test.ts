import { describe, expect, it } from 'vitest'

import type { InventoryItem } from '../api/types'
import {
  applyInventoryChips,
  buildInventoryTiles,
  buildMovePayload,
  candidateMatchesMode,
  isTradeUpEligible,
  tradeUpModeForRarity,
  tradeUpSlotCount,
  uniqueEscrowOrderIds,
} from './inventory'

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
    collection: 'collection-set-community-27',
    collection_name: 'The Operation Broken Fang Collection',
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
    ...overrides,
  }
}

describe('buildMovePayload', () => {
  it('builds a partial stack move payload with explicit qty', () => {
    const payload = buildMovePayload(
      [
        { kind: 'stack', id: 'stk_0001', availableQty: 10, moveQty: 3 },
        { kind: 'instance', id: 'inst_9', availableQty: 1 },
      ],
      'locker_2',
    )
    expect(payload).toEqual({
      instance_ids: ['inst_9'],
      stacks: [{ stack_id: 'stk_0001', qty: 3 }],
      locker_id: 'locker_2',
    })
  })

  it('omits qty for whole-stack moves and clamps partial quantities', () => {
    const payload = buildMovePayload(
      [
        { kind: 'stack', id: 'stk_whole', availableQty: 5 },
        { kind: 'stack', id: 'stk_clamp_high', availableQty: 5, moveQty: 99 },
        { kind: 'stack', id: 'stk_clamp_low', availableQty: 5, moveQty: 0 },
      ],
      null,
    )
    expect(payload).toEqual({
      instance_ids: [],
      stacks: [
        { stack_id: 'stk_whole' },
        { stack_id: 'stk_clamp_high' },
        { stack_id: 'stk_clamp_low', qty: 1 },
      ],
      locker_id: null,
    })
  })
})

describe('trade-up eligibility and slot rules', () => {
  it('uses 10 slots for standard contracts and 5 for Covert contracts', () => {
    expect(tradeUpSlotCount('standard')).toBe(10)
    expect(tradeUpSlotCount('covert')).toBe(5)
    expect(tradeUpModeForRarity('rarity_rare_weapon')).toBe('standard')
    expect(tradeUpModeForRarity('rarity_ancient_weapon')).toBe('covert')
    expect(tradeUpModeForRarity('rarity_ancient')).toBeNull()
    expect(tradeUpModeForRarity('rarity_contraband_weapon')).toBeNull()
  })

  it('filters candidate eligibility by mode and exclusions', () => {
    const standardSkin = item()
    const covertSkin = item({
      id: 'inst_2',
      instance_id: 'inst_2',
      rarity: 'rarity_ancient_weapon',
      rarity_name: 'Covert',
    })
    const souvenir = item({ edition: 'souvenir', id: 'inst_3', instance_id: 'inst_3' })
    const locked = item({ id: 'inst_4', instance_id: 'inst_4', locked: true, status: 'locked' })
    const knife = item({
      id: 'inst_5',
      instance_id: 'inst_5',
      category: 'knives',
      rarity: 'rarity_ancient_weapon',
    })
    expect(isTradeUpEligible(standardSkin)).toBe(true)
    expect(candidateMatchesMode(standardSkin, 'standard')).toBe(true)
    expect(candidateMatchesMode(standardSkin, 'covert')).toBe(false)
    expect(candidateMatchesMode(covertSkin, 'covert')).toBe(true)
    expect(candidateMatchesMode(covertSkin, 'standard')).toBe(false)
    expect(isTradeUpEligible(souvenir)).toBe(false)
    expect(isTradeUpEligible(locked)).toBe(false)
    expect(isTradeUpEligible(knife)).toBe(false)
  })
})

describe('inventory chips and tiles', () => {
  it('applies client presentation chips with AND semantics', () => {
    const stack = item({
      kind: 'stack',
      id: 'stk_1',
      instance_id: null,
      stack_id: 'stk_1',
      sku: 'sticker-34_stack',
      category: 'stickers',
      rarity: 'rarity_rare',
      qty: 4,
      cost_basis_cents: 40,
      unit_cost_cents: 10,
      value_cents: 120,
      unit_value_cents: 30,
      pnl_cents: 80,
      item_type: 'sticker',
    })
    const underwater = item({
      id: 'inst_2',
      instance_id: 'inst_2',
      sku: 'skin-underwater',
      cost_basis_cents: 2_000,
      unit_cost_cents: 2_000,
      value_cents: 1_000,
      unit_value_cents: 1_000,
      pnl_cents: -1_000,
    })
    const highValue = item({
      id: 'inst_3',
      instance_id: 'inst_3',
      sku: 'skin-ruby',
      value_cents: 90_000,
      unit_value_cents: 90_000,
      cost_basis_cents: 80_000,
      pnl_cents: 10_000,
    })
    const entries = [stack, underwater, highValue]
    expect(applyInventoryChips(entries, ['stickers']).map((entry) => entry.id)).toEqual(['stk_1'])
    expect(applyInventoryChips(entries, ['underwater']).map((entry) => entry.id)).toEqual(['inst_2'])
    expect(applyInventoryChips(entries, ['high_value']).map((entry) => entry.id)).toEqual(['inst_3'])
    expect(applyInventoryChips(entries, ['duplicates']).map((entry) => entry.id)).toEqual(['stk_1'])
    expect(applyInventoryChips(entries, ['craft_inputs']).map((entry) => entry.id)).toEqual(['stk_1'])
    expect(applyInventoryChips(entries, ['sell_candidates', 'high_value']).map((entry) => entry.id)).toEqual(['inst_3'])
  })

  it('supports new dynamic category chips for charms, agents, music kits, pins, patches and graffiti', () => {
    const cats: Array<[string, string]> = [
      ['charms', 'Charm | Test'],
      ['agents', 'Agent | Test'],
      ['music_kits', 'Music Kit | Test'],
      ['pins', 'Pin | Test'],
      ['patches', 'Patch | Test'],
      ['graffiti', 'Sealed Graffiti | Test'],
    ]
    const entries = cats.map(([category, name], index) =>
      item({
        id: `stk_${index}`,
        instance_id: null,
        stack_id: `stk_${index}`,
        sku: `${category}-test_stack`,
        name,
        category,
        category_name: category,
        kind: 'stack',
        qty: 1,
        float_micro: null,
        wear: null,
        edition: null,
      }),
    )
    for (const [category] of cats) {
      const matched = applyInventoryChips(entries, [category as never])
      expect(matched).toHaveLength(1)
      expect(matched[0].category).toBe(category)
    }
  })

  it('builds stack tiles and collapses identical unique instances into a bundle', () => {
    const stack = item({
      kind: 'stack',
      id: 'stk_1',
      instance_id: null,
      stack_id: 'stk_1',
      sku: 'crate-1_stack',
      qty: 3,
      value_cents: 300,
      unit_value_cents: 100,
      pnl_cents: 30,
    })
    const instA = item({ id: 'inst_a', instance_id: 'inst_a', value_cents: 1_000, unit_value_cents: 1_000 })
    const instB = item({ id: 'inst_b', instance_id: 'inst_b', value_cents: 1_200, unit_value_cents: 1_200 })
    const collapsed = buildInventoryTiles([stack, instA, instB], false)
    expect(collapsed).toHaveLength(2)
    expect(collapsed[0].kind).toBe('stack')
    expect(collapsed[0].qty).toBe(3)
    expect(collapsed[1].kind).toBe('bundle')
    expect(collapsed[1].qty).toBe(2)
    expect(collapsed[1].valueCents).toBe(2_200)
    expect(collapsed[1].minUnitValueCents).toBe(1_000)
    expect(collapsed[1].maxUnitValueCents).toBe(1_200)

    const flat = buildInventoryTiles([stack, instA, instB], true)
    expect(flat).toHaveLength(3)
    expect(flat[1].kind).toBe('instance')
    expect(flat[1].qty).toBe(1)
  })
})


describe('uniqueEscrowOrderIds', () => {
  it('deduplicates order ids shared by multiple escrowed instances', () => {
    const entries = [
      item({ id: 'inst_1', instance_id: 'inst_1', escrow_order_id: 'ord_1', status: 'listed' }),
      item({ id: 'inst_2', instance_id: 'inst_2', escrow_order_id: 'ord_1', status: 'listed' }),
      item({ id: 'inst_3', instance_id: 'inst_3', escrow_order_id: 'ord_2', status: 'listed' }),
      item({ id: 'inst_4', instance_id: 'inst_4', escrow_order_id: null }),
    ]
    expect(uniqueEscrowOrderIds(entries)).toEqual(['ord_1', 'ord_2'])
    expect(uniqueEscrowOrderIds([])).toEqual([])
  })
})
