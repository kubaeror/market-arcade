import { describe, expect, it } from 'vitest'

import { formatPredictionParam } from './predictions'

describe('prediction resolver param formatting', () => {
  it('formats sample values from known resolver param fields', () => {
    expect(formatPredictionParam('sku', 'skin-ak47-redline_ft_normal')).toContain('Redline')
    expect(formatPredictionParam('category', 'cases_capsules')).toBe('Cases & Capsules')
    expect(formatPredictionParam('target_state', 'reopening')).toBe('Reopening')
    expect(formatPredictionParam('threshold_cents', 125_050)).toBe('$1,250.50')
    expect(formatPredictionParam('rank', 500)).toBe('500')
    expect(formatPredictionParam('window_end_ms', Date.UTC(2026, 0, 12, 14, 35))).toBe(
      'Mon, 12 Jan · 14:35',
    )
    expect(formatPredictionParam('saw_flag', true)).toBe('Yes')
    expect(formatPredictionParam('observed_flag', false)).toBe('No')
    expect(formatPredictionParam('profile_id', 'p_0001')).toBe('#0001')
    expect(formatPredictionParam('target_state', null)).toBeNull()
    expect(formatPredictionParam('nested', { a: 1 })).toBeNull()
    expect(formatPredictionParam('list', [1, 2])).toBeNull()
  })
})
