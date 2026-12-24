import { describe, expect, it } from 'vitest'

import {
  floatBadgeLabels,
  floatTierLabel,
  normalizeFloatBadges,
} from './floatRarity'

describe('floatRarity presentation helpers', () => {
  it('labels every engine badge key consistently', () => {
    expect(floatBadgeLabels(['min_float', 'top_0_01_pct', 'top_0_1_pct', 'top_1_pct', 'top_5_pct', 'top_10_pct'])).toEqual([
      'Min float',
      'Top 0.01% float',
      'Top 0.1% float',
      'Top 1% float',
      'Top 5% float',
      'Top 10% float',
    ])
    expect(floatTierLabel('top_1_pct')).toBe('Top 1% float')
    expect(floatTierLabel('custom_tier')).toBe('Custom tier')
  })

  it('normalizes badges with tier fallback and deduplication', () => {
    expect(normalizeFloatBadges(['top_1_pct', 'top_1_pct'], 'top_1_pct')).toEqual(['top_1_pct'])
    expect(normalizeFloatBadges([], 'min_float')).toEqual(['min_float'])
    expect(normalizeFloatBadges(undefined, null)).toEqual([])
  })
})
