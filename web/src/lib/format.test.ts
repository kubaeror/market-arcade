import { describe, expect, it } from 'vitest'

import {
  centsToInput,
  formatCompact,
  formatCountdown,
  formatDateTime,
  formatDiscountBps,
  formatDuration,
  formatFloatMicro,
  formatIndexMicros,
  formatPercentBps,
  formatQty,
  formatRateBps,
  formatSignedInt,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
  initialsFor,
  parseUsdToCents,
} from './format'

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

describe('signed USD and parsing', () => {
  it('formats signed cents', () => {
    expect(formatSignedUsd(120)).toBe('+$1.20')
    expect(formatSignedUsd(-120)).toBe('-$1.20')
    expect(formatSignedUsd(0)).toBe('$0.00')
  })

  it('parses dollar inputs into integer cents', () => {
    expect(parseUsdToCents('12.34')).toBe(1234)
    expect(parseUsdToCents('$1,234.5')).toBe(123450)
    expect(parseUsdToCents('0.05')).toBe(5)
    expect(parseUsdToCents('0')).toBeNull()
    expect(parseUsdToCents('-1')).toBeNull()
    expect(parseUsdToCents('1.234')).toBeNull()
    expect(parseUsdToCents('abc')).toBeNull()
  })

  it('turns cents back into input strings', () => {
    expect(centsToInput(1234)).toBe('12.34')
    expect(centsToInput(null)).toBe('')
  })
})

describe('percent / basis points / floats', () => {
  it('formats signed bps percentages', () => {
    expect(formatPercentBps(1250)).toBe('+12.50%')
    expect(formatPercentBps(-4500)).toBe('-45.00%')
    expect(formatPercentBps(0)).toBe('0.00%')
    expect(formatPercentBps(1250, { signed: false })).toBe('12.50%')
    expect(formatPercentBps(-4500, { signed: false, decimals: 0, trim: false })).toBe('-45%')
    expect(formatPercentBps(1000, { signed: true, decimals: 1, trim: true })).toBe('+10%')
    expect(formatPercentBps(Number.NaN)).toBe('—')
  })

  it('formats discounts from bps', () => {
    expect(formatDiscountBps(4567)).toBe('-46%')
    expect(formatDiscountBps(-120)).toBe('-1%')
    expect(formatDiscountBps(Number.NaN)).toBe('—')
  })

  it('formats unsigned rates', () => {
    expect(formatRateBps(500)).toBe('5.00%')
    expect(formatRateBps(1000, 0)).toBe('10%')
    expect(formatRateBps(333, 1)).toBe('3.3%')
  })

  it('formats floats stored in micro-units', () => {
    expect(formatFloatMicro(151900)).toBe('0.1519')
    expect(formatFloatMicro(0)).toBe('0.0000')
    expect(formatFloatMicro(null)).toBe('—')
  })
})

describe('quantities and compact numbers', () => {
  it('formats integer quantities with separators', () => {
    expect(formatQty(12345)).toBe('12,345')
    expect(formatQty(0)).toBe('0')
    expect(formatQty(null)).toBe('—')
  })

  it('formats compact values and signed ints', () => {
    expect(formatCompact(12345)).toBe('12.3K')
    expect(formatSignedInt(1203)).toBe('+1,203')
    expect(formatSignedInt(-42)).toBe('-42')
    expect(formatSignedInt(0)).toBe('0')
  })
})

describe('world time, dates and countdowns', () => {
  const sample = Date.UTC(2026, 0, 12, 14, 35) // Mon, 12 Jan 2026 14:35 UTC

  it('formats world time in UTC', () => {
    expect(formatWorldTime(sample)).toBe('Mon, 12 Jan · 14:35')
    expect(formatDateTime(sample)).toBe('12 Jan 2026, 14:35')
    expect(formatDateTime(null)).toBe('—')
  })

  it('formats countdowns', () => {
    expect(formatCountdown(0)).toBe('00:00')
    expect(formatCountdown(65_000)).toBe('01:05')
    expect(formatCountdown(3_661_000)).toBe('01:01:01')
    expect(formatCountdown(90_000_000)).toBe('1d 01h')
    expect(formatCountdown(Number.NaN)).toBe('—')
  })

  it('formats game durations', () => {
    expect(formatDuration(1_800_000)).toBe('30m')
    expect(formatDuration(21_600_000)).toBe('6h')
    expect(formatDuration(172_800_000)).toBe('2d')
    expect(formatDuration(5_400_000)).toBe('1.5h')
  })
})

describe('misc formatting helpers', () => {
  it('formats index micros with two decimals', () => {
    expect(formatIndexMicros(1_024_180_000)).toBe('1,024.18')
  })

  it('derives initials and humanizes keys', () => {
    expect(initialsFor('Alice')).toBe('A')
    expect(initialsFor('Mara Voss')).toBe('MV')
    expect(initialsFor('  ')).toBe('?')
    expect(humanizeKey('big_print')).toBe('Big print')
    expect(humanizeKey('')).toBe('')
  })
})
