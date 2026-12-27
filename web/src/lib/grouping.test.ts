import { describe, expect, it } from 'vitest'

import {
  expandGroup,
  groupBySku,
  selectGroupSubset,
  type OwnedItem,
} from './grouping'

function item(overrides: Partial<OwnedItem> = {}): OwnedItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'skin-ak-redline_ft_normal',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    base_id: 'skin-ak-redline',
    qty: 1,
    float_micro: 100_000,
    unit_value_cents: 1_000,
    value_cents: 1_000,
    locked: false,
    status: 'available',
    tradable: true,
    ...overrides,
  }
}

function stack(overrides: Partial<OwnedItem> = {}): OwnedItem {
  return item({
    kind: 'stack',
    id: 'stk_1',
    instance_id: null,
    stack_id: 'stk_1',
    sku: 'charm-1_stack',
    name: 'Charm | Test',
    float_micro: null,
    floatless: true,
    qty: 3,
    unit_value_cents: 100,
    value_cents: 300,
    ...overrides,
  })
}

const NOW = 1_766_210_000_000
const FUTURE = NOW + 60_000
const PAST = NOW - 1

describe('groupBySku shared SKU grouping', () => {
  it('groups mixed same-SKU unique instances and stackables with counts, qty and summaries', () => {
    const a = item({ id: 'inst_a', instance_id: 'inst_a', float_micro: 100_000, unit_value_cents: 1_000, value_cents: 1_000 })
    const b = item({ id: 'inst_b', instance_id: 'inst_b', float_micro: 400_000, unit_value_cents: 1_500, value_cents: 1_500 })
    const mixedStack = stack({
      id: 'stk_mixed',
      stack_id: 'stk_mixed',
      sku: a.sku,
      name: 'AK-47 | Redline',
      qty: 3,
      unit_value_cents: 1_200,
      value_cents: 3_600,
    })
    const otherStack = stack({ id: 'stk_other', stack_id: 'stk_other', sku: 'crate-4669_stack', name: 'CS20 Case', qty: 2 })
    const groups = groupBySku([a, otherStack, mixedStack, b])

    expect(groups.map((group) => group.sku)).toEqual([a.sku, 'crate-4669_stack'])
    expect(groups[0]).toMatchObject({
      sku: a.sku,
      displayName: 'AK-47 | Redline',
      count: 3,
      qty: 5,
      minValueCents: 1_000,
      maxValueCents: 1_500,
      totalValueCents: 6_100,
      floatRangeMicro: { minMicro: 100_000, maxMicro: 400_000 },
      locks: 0,
      nonTradable: 0,
    })
    expect(groups[0].instances.map((entry) => entry.id)).toEqual(['inst_a', 'inst_b'])
    expect(groups[0].stacks.map((entry) => entry.id)).toEqual(['stk_mixed'])
    expect(groups[0].items.map((entry) => entry.id)).toEqual(['inst_a', 'stk_mixed', 'inst_b'])
    expect(groups[1]).toMatchObject({
      sku: 'crate-4669_stack',
      displayName: 'CS20 Case',
      count: 1,
      qty: 2,
      minValueCents: 100,
      maxValueCents: 100,
      floatRangeMicro: null,
    })
    expect(groups[1].stacks).toHaveLength(1)
    expect(groups[1].instances).toHaveLength(0)
  })

  it('returns no groups for empty input and treats floatless entries as having no float range', () => {
    expect(groupBySku([])).toEqual([])
    const floatless = item({
      id: 'inst_floatless',
      instance_id: 'inst_floatless',
      sku: 'skin-floatless_normal',
      float_micro: 0,
      floatless: true,
    })
    const groups = groupBySku([floatless])
    expect(groups).toHaveLength(1)
    expect(groups[0].floatRangeMicro).toBeNull()
  })

  it('counts locked/listed and non-tradable entries, respecting expired locks with nowMs', () => {
    const available = item({ id: 'inst_ok', instance_id: 'inst_ok' })
    const locked = item({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      locked: true,
      lock_scope: 'non_market',
      locked_non_market: true,
      locked_market: false,
      unlock_at_ms: FUTURE,
      status: 'locked',
    })
    const expired = item({
      id: 'inst_expired',
      instance_id: 'inst_expired',
      locked: true,
      lock_scope: 'both',
      unlock_at_ms: PAST,
      status: 'locked',
    })
    const listed = item({
      id: 'inst_listed',
      instance_id: 'inst_listed',
      status: 'listed',
      escrow_order_id: 'ord_1',
      locked: false,
    })
    const key = stack({ id: 'stk_key', stack_id: 'stk_key', sku: available.sku, tradable: false })
    const [group] = groupBySku([available, locked, expired, listed, key], { nowMs: NOW })
    expect(group.count).toBe(5)
    expect(group.locks).toBe(2)
    expect(group.nonTradable).toBe(1)
  })
})

describe('selectGroupSubset deterministic partial selection', () => {
  function modeGroup() {
    return groupBySku([
      item({ id: 'inst_a', instance_id: 'inst_a', unit_value_cents: 1_200, value_cents: 1_200, ask_price_cents: 500, buyback_cents: 300 }),
      item({ id: 'inst_b', instance_id: 'inst_b', unit_value_cents: 800, value_cents: 800, ask_price_cents: 400, buyback_cents: 500 }),
      item({ id: 'inst_c', instance_id: 'inst_c', unit_value_cents: 1_500, value_cents: 1_500, ask_price_cents: 700, buyback_cents: 100 }),
      item({ id: 'inst_d', instance_id: 'inst_d', unit_value_cents: 1_000, value_cents: 1_000, ask_price_cents: 300, buyback_cents: 400 }),
    ])[0]
  }

  it('picks cheapest/lowest-value first for give, lowest ask for receive/vault-buy and highest buyback for sell', () => {
    const group = modeGroup()

    const give = selectGroupSubset(group, 2, 'give')
    expect(give.instanceIds).toEqual(['inst_b', 'inst_d'])
    expect(give.instances.map((entry) => entry.id)).toEqual(['inst_b', 'inst_d'])
    expect(give.qty).toBe(2)
    expect(give.count).toBe(2)
    expect(give.valueCents).toBe(1_800)
    expect(give.stacks).toEqual([])

    const receive = selectGroupSubset(group, 2, 'receive')
    expect(receive.instanceIds).toEqual(['inst_d', 'inst_b'])
    expect(receive.valueCents).toBe(1_800)

    const vaultBuy = selectGroupSubset(group, 2, 'vault-buy')
    expect(vaultBuy.instanceIds).toEqual(['inst_d', 'inst_b'])

    const sell = selectGroupSubset(group, 2, 'sell')
    expect(sell.instanceIds).toEqual(['inst_b', 'inst_d'])
    expect(sell.valueCents).toBe(1_800)
  })

  it('is deterministic regardless of input order and uses ids as final tie-break', () => {
    const entries = [
      item({ id: 'inst_z', instance_id: 'inst_z', unit_value_cents: 1_000, value_cents: 1_000 }),
      item({ id: 'inst_a', instance_id: 'inst_a', unit_value_cents: 1_000, value_cents: 1_000 }),
      item({ id: 'inst_m', instance_id: 'inst_m', unit_value_cents: 500, value_cents: 500 }),
    ]
    const forward = selectGroupSubset(groupBySku(entries)[0], 2, 'give')
    const reversed = selectGroupSubset(groupBySku([...entries].reverse())[0], 2, 'give')
    expect(forward.instanceIds).toEqual(['inst_m', 'inst_a'])
    expect(reversed.instanceIds).toEqual(['inst_m', 'inst_a'])
  })

  it('preserves best (lowest) floats by default for give ties', () => {
    const group = groupBySku([
      item({ id: 'inst_best', instance_id: 'inst_best', float_micro: 100_000, unit_value_cents: 1_000, value_cents: 1_000 }),
      item({ id: 'inst_worst', instance_id: 'inst_worst', float_micro: 900_000, unit_value_cents: 1_000, value_cents: 1_000 }),
    ])[0]
    expect(selectGroupSubset(group, 1, 'give').instanceIds).toEqual(['inst_worst'])
    expect(selectGroupSubset(group, 2, 'give').instanceIds).toEqual(['inst_worst', 'inst_best'])
    expect(selectGroupSubset(group, 1, 'receive').instanceIds).toEqual(['inst_best'])
  })

  it('excludes locked/listed/non-tradable entries, clamps qty and respects platform locks', () => {
    const group = groupBySku(
      [
        item({ id: 'inst_ok', instance_id: 'inst_ok', unit_value_cents: 1_000, value_cents: 1_000 }),
        item({
          id: 'inst_nonmarket_locked',
          instance_id: 'inst_nonmarket_locked',
          unit_value_cents: 100,
          value_cents: 100,
          locked: true,
          lock_scope: 'non_market',
          locked_non_market: true,
          locked_market: false,
          unlock_at_ms: FUTURE,
          status: 'locked',
        }),
        item({
          id: 'inst_market_locked',
          instance_id: 'inst_market_locked',
          unit_value_cents: 200,
          value_cents: 200,
          locked: true,
          lock_scope: 'market',
          locked_market: true,
          locked_non_market: false,
          unlock_at_ms: FUTURE,
          status: 'locked',
        }),
        item({ id: 'inst_listed', instance_id: 'inst_listed', value_cents: 100, unit_value_cents: 100, status: 'listed', escrow_order_id: 'ord_1' }),
        item({ id: 'inst_nontradable', instance_id: 'inst_nontradable', value_cents: 100, unit_value_cents: 100, tradable: false }),
        item({
          id: 'inst_expired_lock',
          instance_id: 'inst_expired_lock',
          value_cents: 1_400,
          unit_value_cents: 1_400,
          locked: true,
          lock_scope: 'non_market',
          unlock_at_ms: PAST,
          status: 'locked',
        }),
      ],
      { nowMs: NOW },
    )[0]

    const selection = selectGroupSubset(group, 99, 'give', { nowMs: NOW })
    expect(selection.instanceIds).toEqual(['inst_market_locked', 'inst_ok', 'inst_expired_lock'])
    expect(selection.qty).toBe(3)

    const zero = selectGroupSubset(group, 0, 'give', { nowMs: NOW })
    expect(zero).toMatchObject({ qty: 0, count: 0, instanceIds: [], stacks: [], valueCents: 0 })
    expect(selectGroupSubset(group, -5, 'give', { nowMs: NOW }).qty).toBe(0)

    const allBlocked = groupBySku([
      item({ id: 'inst_locked', instance_id: 'inst_locked', locked: true, lock_scope: 'non_market', locked_non_market: true, status: 'locked' }),
      item({ id: 'inst_bad', instance_id: 'inst_bad', tradable: false }),
    ])[0]
    expect(selectGroupSubset(allBlocked, 5, 'sell').qty).toBe(0)
  })

  it('honours manual instance overrides and still excludes blocked/non-tradable ids', () => {
    const group = groupBySku(
      [
        item({ id: 'inst_a', instance_id: 'inst_a', unit_value_cents: 1_000, value_cents: 1_000 }),
        item({ id: 'inst_b', instance_id: 'inst_b', unit_value_cents: 800, value_cents: 800 }),
        item({ id: 'inst_c', instance_id: 'inst_c', unit_value_cents: 1_500, value_cents: 1_500 }),
        item({ id: 'inst_locked', instance_id: 'inst_locked', unit_value_cents: 100, value_cents: 100, locked: true, lock_scope: 'non_market', locked_non_market: true, status: 'locked' }),
      ],
      { nowMs: NOW },
    )[0]

    const manual = selectGroupSubset(group, 2, 'give', { manualInstanceIds: ['inst_c', 'inst_a', 'inst_locked'], nowMs: NOW })
    expect(manual.instanceIds).toEqual(['inst_c', 'inst_a'])
    expect(manual.instances.map((entry) => entry.id)).toEqual(['inst_c', 'inst_a'])
    expect(manual.qty).toBe(2)
    expect(manual.valueCents).toBe(2_500)
  })

  it('selects exact stack quantities and combines multiple stacks deterministically', () => {
    const single = groupBySku([stack({ qty: 10, unit_value_cents: 500, value_cents: 5_000 })])[0]
    const partial = selectGroupSubset(single, 3, 'sell')
    expect(partial.instanceIds).toEqual([])
    expect(partial.stackLines).toEqual([{ sku: single.sku, qty: 3 }])
    expect(partial.stacks).toHaveLength(1)
    expect(partial.stacks[0]).toMatchObject({ sku: single.sku, stackId: 'stk_1', qty: 3 })
    expect(partial.qty).toBe(3)
    expect(partial.count).toBe(1)
    expect(partial.valueCents).toBe(1_500)
    expect(selectGroupSubset(single, 99, 'sell').stackLines).toEqual([{ sku: single.sku, qty: 10 }])
    expect(selectGroupSubset(single, 0, 'sell').stacks).toEqual([])

    const twoStacks = groupBySku([
      stack({ id: 'stk_b', stack_id: 'stk_b', qty: 4, unit_value_cents: 500, value_cents: 2_000 }),
      stack({ id: 'stk_a', stack_id: 'stk_a', qty: 6, unit_value_cents: 500, value_cents: 3_000 }),
    ])[0]
    const mixed = selectGroupSubset(twoStacks, 7, 'sell')
    expect(mixed.stacks.map((entry) => ({ id: entry.stackId, qty: entry.qty }))).toEqual([
      { id: 'stk_a', qty: 6 },
      { id: 'stk_b', qty: 1 },
    ])
    expect(mixed.stackLines).toEqual([{ sku: twoStacks.sku, qty: 7 }])
  })
})

describe('expandGroup and immutability', () => {
  it('expands instance and stack details with ids, floats, values, locks and tradability', () => {
    const locked = item({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      float_micro: 250_000,
      unit_value_cents: 1_300,
      value_cents: 1_300,
      locked: true,
      lock_scope: 'non_market',
      locked_non_market: true,
      unlock_at_ms: FUTURE,
      status: 'locked',
    })
    const nonTradable = item({
      id: 'inst_bad',
      instance_id: 'inst_bad',
      float_micro: 50_000,
      unit_value_cents: 1_100,
      value_cents: 1_100,
      tradable: false,
    })
    const stk = stack({
      id: 'stk_1',
      stack_id: 'stk_1',
      sku: locked.sku,
      qty: 4,
      unit_value_cents: 200,
      value_cents: 800,
    })
    const [group] = groupBySku([locked, nonTradable, stk], { nowMs: NOW })
    const rows = expandGroup(group, { nowMs: NOW })
    expect(rows.map((row) => row.id)).toEqual(['inst_locked', 'inst_bad', 'stk_1'])
    expect(rows[0]).toMatchObject({
      isInstance: true,
      qty: 1,
      unitValueCents: 1_300,
      valueCents: 1_300,
      floatMicro: 250_000,
      locked: true,
      listed: false,
      nonTradable: false,
    })
    expect(rows[1]).toMatchObject({ id: 'inst_bad', locked: false, nonTradable: true, floatMicro: 50_000 })
    expect(rows[2]).toMatchObject({
      isInstance: false,
      qty: 4,
      unitValueCents: 200,
      valueCents: 800,
      floatMicro: null,
      locked: false,
      listed: false,
      nonTradable: false,
    })
  })

  it('does not mutate input items or group ordering', () => {
    const items = Object.freeze([
      Object.freeze(item({ id: 'inst_a', instance_id: 'inst_a', value_cents: 1_000, unit_value_cents: 1_000 })),
      Object.freeze(item({ id: 'inst_b', instance_id: 'inst_b', value_cents: 1_500, unit_value_cents: 1_500 })),
    ])
    const before = JSON.stringify(items)
    const [group] = groupBySku(items as OwnedItem[])
    const beforeGroup = JSON.stringify(group)
    selectGroupSubset(group, 1, 'sell')
    selectGroupSubset(group, 1, 'give', { manualInstanceIds: ['inst_b'] })
    expandGroup(group)
    expect(JSON.stringify(items)).toBe(before)
    expect(JSON.stringify(group)).toBe(beforeGroup)
    expect(group.items.map((entry) => entry.id)).toEqual(['inst_a', 'inst_b'])
  })
})
