import { describe, expect, it } from 'vitest'

import {
  centsToInput,
  centsToPlainDollar,
  formatCountdown,
  formatDateTime,
  formatDiscountBps,
  formatDuration,
  formatFloatMicro,
  formatIndexMicros,
  formatPercentBps,
  formatQty,
  formatRateBps,
  formatSignedUsd,
  formatUsd,
  formatWorldDate,
  formatWorldTime,
  humanizeKey,
  initialsFor,
  parseUsdToCents,
  pluralize,
  pluralWord,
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
    expect(centsToInput(1)).toBe('0.01')
    expect(centsToInput(null)).toBe('')
  })

  it('round-trips exact cents through shared inputs and plain CSV dollars', () => {
    for (const input of ['0.01', '$1,234.50', '12.34', ' 5 ', '1000000.99']) {
      const cents = parseUsdToCents(input)
      expect(cents).not.toBeNull()
      expect(parseUsdToCents(centsToInput(cents))).toBe(cents)
    }
    expect(parseUsdToCents('1.234')).toBeNull()
    expect(parseUsdToCents('1e2')).toBeNull()
    expect(parseUsdToCents('0x10')).toBeNull()
    expect(parseUsdToCents('$0')).toBeNull()
    expect(parseUsdToCents('0.00')).toBeNull()
    expect(parseUsdToCents('-0.01')).toBeNull()
    expect(centsToPlainDollar(123456)).toBe('1234.56')
    expect(centsToPlainDollar(-50)).toBe('-0.50')
    expect(centsToPlainDollar(null)).toBe('')
    expect(centsToPlainDollar(1)).toBe('0.01')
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

describe('quantities', () => {
  it('formats integer quantities with separators', () => {
    expect(formatQty(12345)).toBe('12,345')
    expect(formatQty(0)).toBe('0')
    expect(formatQty(null)).toBe('—')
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
  it('formats world date labels', () => {
    const sample = Date.UTC(2026, 0, 12, 14, 35)
    expect(formatWorldDate(sample)).toBe('12 Jan')
    expect(formatWorldDate(null)).toBe('—')
  })

  it('pluralizes counts without literal (s) suffixes', () => {
    expect(pluralWord(1, 'item')).toBe('item')
    expect(pluralWord(2, 'item')).toBe('items')
    expect(pluralWord(0, 'fill')).toBe('fills')
    expect(pluralWord(1, 'box', 'boxes')).toBe('box')
    expect(pluralize(1, 'position')).toBe('1 position')
    expect(pluralize(3, 'position')).toBe('3 positions')
    expect(pluralize(1200, 'unit')).toBe('1,200 units')
  })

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
