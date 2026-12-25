import { describe, expect, it } from 'vitest'

import { floatDisplayText, floatView, isFloatless } from './floatView'

describe('floatView presentation helpers', () => {
  it('resolves normal float metadata from instance or summary fields', () => {
    expect(
      floatView({
        floatless: false,
        float_micro: 67_300,
        float_percentile_bps: 4_200,
        float_tier: 'top_1_pct',
        float_badges: ['top_1_pct'],
      }),
    ).toEqual({
      floatless: false,
      float_micro: 67_300,
      float_percentile_bps: 4_200,
      float_tier: 'top_1_pct',
      float_badges: ['top_1_pct'],
    })
    expect(
      floatView({
        preview_float_micro: 42_000,
        preview_float_percentile_bps: 4_200,
        preview_float_tier: 'top_1_pct',
        preview_float_badges: ['top_1_pct'],
      }),
    ).toMatchObject({
      floatless: false,
      float_micro: 42_000,
      float_percentile_bps: 4_200,
      float_tier: 'top_1_pct',
      float_badges: ['top_1_pct'],
    })
  })

  it('suppresses false 0.0000 floats, percentiles and badges for floatless rows', () => {
    const view = floatView({
      floatless: true,
      float_micro: 0,
      float_percentile_bps: 0,
      float_tier: 'min_float',
      float_badges: ['min_float'],
      preview_float_micro: 0,
      preview_float_percentile_bps: 0,
      preview_float_tier: 'min_float',
      preview_float_badges: ['min_float'],
    })
    expect(isFloatless({ floatless: true })).toBe(true)
    expect(view).toEqual({
      floatless: true,
      float_micro: null,
      float_percentile_bps: null,
      float_tier: null,
      float_badges: [],
    })
    expect(
      floatDisplayText({ floatless: true, float_micro: 0 }),
    ).toBeNull()
    expect(floatDisplayText({ floatless: false, float_micro: 67_300 })).toBe('0.0673')
    expect(floatDisplayText({ floatless: false, float_micro: null })).toBeNull()
  })

  it('treats missing floatless metadata as non-floatless', () => {
    expect(isFloatless({})).toBe(false)
    expect(floatView({}).floatless).toBe(false)
  })
})
