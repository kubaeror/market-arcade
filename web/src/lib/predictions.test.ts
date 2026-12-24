import { describe, expect, it } from 'vitest'

import { formatPredictionParam, predictionPositionStatusLabel } from './predictions'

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

describe('prediction position status labels', () => {
  it('maps position status enums and past-close open positions to friendly labels', () => {
    expect(predictionPositionStatusLabel('open', 2_000, 1_000)).toBe('Open')
    expect(predictionPositionStatusLabel('open', 1_000, 1_000)).toBe('Closed')
    expect(predictionPositionStatusLabel('closed', 2_000, 1_000)).toBe(
      'Closed · awaiting resolution',
    )
    expect(predictionPositionStatusLabel('resolved', 2_000, 3_000)).toBe('Resolved')
    expect(predictionPositionStatusLabel('void', 2_000, 3_000)).toBe('Void · configured payout')
  })
})
