import { describe, expect, it } from 'vitest'

import type { ContainerOutcome } from '../api/types'
import {
  marketLinksFromOutcomes,
  moveSourcesFromOutcomes,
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
  it('dedupes Market links by SKU when repeated drops share a canonical stack id', () => {
    const outcomes = [
      outcome({ stack_id: 'stk_1' }),
      outcome({ stack_id: 'stk_1' }),
      outcome({ sku: 'sticker-35_stack', base_id: 'sticker-35', display_name: 'Sticker | Apple', stack_id: 'stk_2' }),
      outcome({ sku: 'sticker-35_stack', base_id: 'sticker-35', display_name: 'Sticker | Apple', stack_id: 'stk_2' }),
    ]
    expect(marketLinksFromOutcomes(outcomes, lookup)).toEqual([
      { sku: 'sticker-34_stack', name: 'Sticker | Banana' },
      { sku: 'sticker-35_stack', name: 'Sticker | Apple' },
    ])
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
