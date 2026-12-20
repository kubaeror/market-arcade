import { describe, expect, it } from 'vitest'

import { formatUsd } from './format'

describe('formatUsd', () => {
  it('formats cents with thousands separators and two decimals', () => {
    expect(formatUsd(123456)).toBe('$1,234.56')
    expect(formatUsd(100000)).toBe('$1,000.00')
    expect(formatUsd(0)).toBe('$0.00')
    expect(formatUsd(5)).toBe('$0.05')
  })

  it('formats negative amounts with a leading minus', () => {
    expect(formatUsd(-250)).toBe('-$2.50')
  })

  it('renders a dash for non-finite input', () => {
    expect(formatUsd(Number.NaN)).toBe('—')
  })
})
