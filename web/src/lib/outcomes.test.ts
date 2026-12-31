import { describe, expect, it } from 'vitest'

import type { GameOutcomeRef } from '../api/games'
import type { ContainerOutcome } from '../api/types'
import { buildBulkListingModel } from './marketListing'
import {
  commonBlockReasons,
  listingEntriesFromGameOutcomes,
  listingEntriesFromOutcomes,
  marketBlockReasons,
  moveSourcesFromOutcomes,
  outcomeRefsFor,
  sellBlockReasons,
  sellCandidatesFromOutcomes,
} from './outcomes'

function outcome(overrides: Partial<ContainerOutcome> = {}): ContainerOutcome {
  return {
    sku: 'sticker-34_stack',
    base_id: 'sticker-34',
    display_name: 'Sticker | Banana',
    image: 'sticker-34.png',
    rarity: 'rarity_common',
    group: 'Sticker',
    is_rare_special: false,
    instance_id: null,
    stack_id: 'stk_1',
    float_micro: null,
    wear: null,
    edition: null,
    pattern_seed: null,
    pattern_label: null,
    stat_trak: false,
    estimated_value_cents: 33,
    cost_basis_cents: 30,
    big_pull: false,
    ...overrides,
  }
}

const lookup = new Map([
  ['sticker-34_stack', { name: 'Sticker | Banana', image: 'sticker-34.png' }],
  ['sticker-35_stack', { name: 'Sticker | Apple', image: 'sticker-35.png' }],
])

describe('outcome helpers', () => {
  it('builds exact-id Market listing entries with lock scope for container outcomes', () => {
    const now = 1_766_210_000_000
    const unlock = now + 60_000
    const outcomes = [
      outcome({ stack_id: 'stk_1' }),
      outcome({ stack_id: 'stk_1' }),
      outcome({
        sku: 'skin-ak-redline_ft_normal',
        base_id: 'skin-ak-redline',
        display_name: 'AK-47 | Redline',
        image: 'skin-ak.png',
        instance_id: 'inst_out',
        stack_id: null,
        float_micro: 123_456,
      }),
    ]
    const entries = listingEntriesFromOutcomes(outcomes, lookup, {
      lockScope: 'non_market',
      lockUntilMs: unlock,
      nowMs: now,
    })
    expect(entries).toHaveLength(3)
    expect(entries[0]).toMatchObject({
      kind: 'stack',
      id: 'stk_1',
      stack_id: 'stk_1',
      sku: 'sticker-34_stack',
      qty: 1,
      locked: true,
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: unlock,
    })
    expect(entries[2]).toMatchObject({
      kind: 'instance',
      id: 'inst_out',
      instance_id: 'inst_out',
      sku: 'skin-ak-redline_ft_normal',
      unit_value_cents: 33,
      locked: true,
      locked_market: false,
      locked_non_market: true,
    })
    const model = buildBulkListingModel(entries, now)
    expect(model.rows.map((row) => [row.sku, row.qty])).toEqual([
      ['sticker-34_stack', 2],
      ['skin-ak-redline_ft_normal', 1],
    ])
    const marketLocked = listingEntriesFromOutcomes([outcome()], lookup, {
      lockScope: 'market',
      lockUntilMs: unlock,
      nowMs: now,
    })
    const blockedModel = buildBulkListingModel(marketLocked, now)
    expect(blockedModel.rows).toHaveLength(0)
    expect(blockedModel.excluded).toHaveLength(1)
  })

  it('builds exact-id Market listing entries from game outcome refs with deduped stack qty', () => {
    const entries = listingEntriesFromGameOutcomes(
      [
        { kind: 'stack', item_id: 'stk_1', sku: 'sticker-mystery', estimated_value_cents: 600 },
        { kind: 'stack', item_id: 'stk_1', sku: 'sticker-mystery', estimated_value_cents: 600 },
        {
          kind: 'instance',
          item_id: 'inst_1',
          sku: 'skin-target',
          display_name: 'Target Skin',
          estimated_value_cents: 800,
        },
      ],
      { nowMs: 1_766_210_000_000 },
    )
    expect(entries).toHaveLength(2)
    expect(entries[0]).toMatchObject({
      kind: 'stack',
      id: 'stk_1',
      stack_id: 'stk_1',
      qty: 2,
      unit_value_cents: 600,
    })
    expect(entries[1]).toMatchObject({
      kind: 'instance',
      id: 'inst_1',
      instance_id: 'inst_1',
      name: 'Target Skin',
      unit_value_cents: 800,
    })
  })

  it('merges repeated stack outcomes by canonical id for sell and move candidates', () => {
    const outcomes = [
      outcome({ stack_id: 'stk_1' }),
      outcome({ stack_id: 'stk_1' }),
    ]
    const sell = sellCandidatesFromOutcomes(outcomes, lookup)
    expect(sell).toHaveLength(1)
    expect(sell[0]?.available).toBe(2)
    const moves = moveSourcesFromOutcomes(outcomes, lookup)
    expect(moves).toHaveLength(1)
    expect(moves[0]?.availableQty).toBe(2)
  })

  it('suppresses false float labels for floatless/absent-bound unique outcomes', () => {
    const outcomes = [
      outcome({
        sku: 'knife-vanilla_fn_normal',
        base_id: 'knife-vanilla',
        display_name: '★ Knife',
        instance_id: 'inst_1',
        stack_id: null,
        float_micro: 0,
        min_float_micro: null,
        max_float_micro: null,
        float_badges: ['min_float'],
      }),
    ]
    const sell = sellCandidatesFromOutcomes(outcomes, new Map())
    expect(sell[0]?.variantLine).not.toContain('0.0000')
    const moves = moveSourcesFromOutcomes(outcomes, new Map())
    expect(moves[0]?.variantLine).not.toContain('0.0000')
  })
})

function outcomeRef(overrides: Partial<GameOutcomeRef> = {}): GameOutcomeRef {
  return {
    kind: 'instance',
    item_id: 'inst_1',
    sku: 'skin-ak-redline_ft_normal',
    estimated_value_cents: 2_000,
    ...overrides,
  }
}

describe('game outcome sell helpers', () => {
  it('dedupes repeated canonical stack refs with summed qty and keeps unique instances', () => {
    const refs = outcomeRefsFor([
      outcomeRef({ kind: 'stack', item_id: 'stk_1', sku: 'case-1' }),
      outcomeRef({ kind: 'stack', item_id: 'stk_1', sku: 'case-1' }),
      outcomeRef({ kind: 'instance', item_id: 'inst_1' }),
      outcomeRef({ kind: 'instance', item_id: 'inst_1' }),
      outcomeRef({ kind: 'instance', item_id: 'inst_2' }),
    ])
    expect(refs).toEqual([
      { kind: 'stack', item_id: 'stk_1', qty: 2 },
      { kind: 'instance', item_id: 'inst_1', qty: 1 },
      { kind: 'instance', item_id: 'inst_2', qty: 1 },
    ])
  })

  it('reports common block reasons for promo, unavailable and missing SKU outcomes', () => {
    expect(
      commonBlockReasons(
        outcomeRef({ promo: true, available: false, unavailable_reason: 'Already sold' }),
      ),
    ).toEqual([
      'Promo purchase cannot be sold through game result actions',
      'Already sold',
    ])
    expect(commonBlockReasons(outcomeRef({ sku: '  ' }))).toEqual(['Missing SKU'])
    expect(commonBlockReasons(outcomeRef())).toEqual([])
  })

  it('applies platform-specific lock block reasons and ignores expired locks', () => {
    const now = 1_766_210_000_000
    const unlock = now + 60_000
    const marketLocked = outcomeRef({
      locked: true,
      lock_scope: 'market',
      unlock_at_ms: unlock,
    })
    expect(sellBlockReasons(marketLocked, now)).toEqual([])
    expect(marketBlockReasons(marketLocked, now)).toEqual([
      expect.stringContaining('Locked on Market'),
    ])

    const vaultLocked = outcomeRef({
      locked: true,
      lock_scope: 'non_market',
      unlock_at_ms: unlock,
    })
    expect(marketBlockReasons(vaultLocked, now)).toEqual([])
    expect(sellBlockReasons(vaultLocked, now)).toEqual([
      expect.stringContaining('Locked on Vault/Trade'),
    ])

    const expired = outcomeRef({
      locked: true,
      lock_scope: 'both',
      unlock_at_ms: now - 1,
    })
    expect(sellBlockReasons(expired, now)).toEqual([])
    expect(marketBlockReasons(expired, now)).toEqual([])
  })
})
