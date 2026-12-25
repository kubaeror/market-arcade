import { describe, expect, it } from 'vitest'

import {
  floatBadgeLabels,
  floatPercentileLabel,
  floatTierLabel,
  normalizeFloatBadges,
} from './floatRarity'

describe('floatRarity presentation helpers', () => {
  it('labels every engine badge key consistently as range-based thresholds', () => {
    expect(floatBadgeLabels(['min_float', 'top_0_01_pct', 'top_0_1_pct', 'top_1_pct', 'top_5_pct', 'top_10_pct'])).toEqual([
      'Min float',
      'Top 0.01% of range',
      'Top 0.1% of range',
      'Top 1% of range',
      'Top 5% of range',
      'Top 10% of range',
    ])
    expect(floatTierLabel('top_1_pct')).toBe('Top 1% of range')
    expect(floatTierLabel('custom_tier')).toBe('Custom tier')
  })

  it('labels percentiles as relative to the variant range', () => {
    expect(floatPercentileLabel(0)).toBe('Top 0% of range')
    expect(floatPercentileLabel(10)).toBe('Top 0.1% of range')
    expect(floatPercentileLabel(77)).toBe('Top 0.77% of range')
    expect(floatPercentileLabel(12_345)).toBe('Top 100% of range')
    expect(floatPercentileLabel(Number.NaN)).toBe('Top 0% of range')
  })

  it('normalizes badges with tier fallback and deduplication', () => {
    expect(normalizeFloatBadges(['top_1_pct', 'top_1_pct'], 'top_1_pct')).toEqual(['top_1_pct'])
    expect(normalizeFloatBadges([], 'min_float')).toEqual(['min_float'])
    expect(normalizeFloatBadges(undefined, null)).toEqual([])
  })
})
