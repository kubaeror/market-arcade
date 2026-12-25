import { describe, expect, it } from 'vitest'

import {
  decodeCompactOutcome,
  prefersReducedMotion,
  resolveCaseName,
} from './gameReplay'

describe('gameReplay compact decode', () => {
  it('decodes instance and stack compact tuples without loss', () => {
    expect(
      decodeCompactOutcome([
        'i',
        'inst_1',
        'skin-ak_ft_normal',
        1_250,
        8_733,
        123_456,
        'blue_gem',
        42,
      ]),
    ).toEqual({
      kind: 'instance',
      item_id: 'inst_1',
      sku: 'skin-ak_ft_normal',
      estimated_value_cents: 1_250,
      roll_bps: 8_733,
      float_micro: 123_456,
      pattern_tier: 'blue_gem',
      pattern_seed: 42,
    })
    expect(
      decodeCompactOutcome(['s', 'stk_1', 'sticker-34_stack', 33, 1_000, null, null, null]),
    ).toEqual({
      kind: 'stack',
      item_id: 'stk_1',
      sku: 'sticker-34_stack',
      estimated_value_cents: 33,
      roll_bps: 1_000,
      float_micro: null,
      pattern_tier: null,
      pattern_seed: null,
    })
  })
})

describe('gameReplay case name resolution', () => {
  it('uses trimmed mapped names and falls back to case ids or Unknown case', () => {
    const names = new Map<string, string>([
      ['gcase_0001', '  Standard Alpha Case  '],
      ['gcase_0002', '   '],
    ])
    expect(resolveCaseName('gcase_0001', names)).toBe('Standard Alpha Case')
    expect(resolveCaseName('gcase_0002', names)).toBe('gcase_0002')
    expect(resolveCaseName('gcase_0003', names)).toBe('gcase_0003')
    expect(resolveCaseName('gcase_0003', null)).toBe('gcase_0003')
    expect(resolveCaseName('', names)).toBe('Unknown case')
  })
})

describe('prefersReducedMotion', () => {
  it('returns false without matchMedia or on errors and follows the media query otherwise', () => {
    expect(prefersReducedMotion()).toBe(false)
    const original = window.matchMedia
    try {
      window.matchMedia = ((query: string) => ({
        matches: query.includes('reduce'),
        media: query,
        onchange: null,
        addListener: () => undefined,
        removeListener: () => undefined,
        addEventListener: () => undefined,
        removeEventListener: () => undefined,
        dispatchEvent: () => false,
      })) as unknown as typeof window.matchMedia
      expect(prefersReducedMotion()).toBe(true)
      window.matchMedia = (() => {
        throw new Error('unsupported')
      }) as unknown as typeof window.matchMedia
      expect(prefersReducedMotion()).toBe(false)
    } finally {
      window.matchMedia = original
    }
  })
})
