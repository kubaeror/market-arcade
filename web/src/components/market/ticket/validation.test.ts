import { describe, expect, it } from 'vitest'

import {
  parsePositiveInt,
  requestKey,
  validateAdvancedTicket,
  validateIcebergTicket,
  validateLadderTicket,
  validateLimitTicket,
  validateMarketTicket,
  withMarketConfirm,
} from './validation'

describe('ticket field parsing', () => {
  it('accepts only positive whole integers', () => {
    expect(parsePositiveInt('12')).toBe(12)
    expect(parsePositiveInt(' 3 ')).toBe(3)
    expect(parsePositiveInt('0')).toBeNull()
    expect(parsePositiveInt('-2')).toBeNull()
    expect(parsePositiveInt('1.5')).toBeNull()
    expect(parsePositiveInt('abc')).toBeNull()
  })
})

describe('validateLimitTicket', () => {
  const base = {
    sku: 'sku_1',
    side: 'buy' as const,
    price: '12.50',
    qty: '2',
    unique: false,
    selectedIds: [] as string[],
    availableStack: null as number | null,
  }

  it('builds a valid buy request', () => {
    const result = validateLimitTicket(base)
    expect(result.valid).toBe(true)
    expect(result.request).toEqual({
      kind: 'limit',
      side: 'buy',
      sku: 'sku_1',
      price_cents: 1250,
      qty: 2,
      instance_ids: null,
      quote_id: null,
    })
  })

  it('passes through the stale-quote guard id', () => {
    const result = validateLimitTicket({ ...base, quoteId: 'quote-123' })
    expect(result.valid).toBe(true)
    expect(result.request?.quote_id).toBe('quote-123')
  })

  it('reports invalid price and quantity', () => {
    const result = validateLimitTicket({ ...base, price: '0', qty: '0' })
    expect(result.valid).toBe(false)
    expect(result.request).toBeNull()
    expect(result.errors.price).toBeTruthy()
    expect(result.errors.qty).toBeTruthy()
  })

  it('requires selecting owned instances for unique sells', () => {
    const missing = validateLimitTicket({ ...base, side: 'sell', unique: true })
    expect(missing.valid).toBe(false)
    expect(missing.errors.instances).toBeTruthy()

    const selected = validateLimitTicket({
      ...base,
      side: 'sell',
      unique: true,
      selectedIds: ['inst_1', 'inst_2'],
      qty: '99',
    })
    expect(selected.valid).toBe(true)
    expect(selected.request?.qty).toBe(2)
    expect(selected.request?.instance_ids).toEqual(['inst_1', 'inst_2'])
  })

  it('caps stack sells at available quantity and includes the platform-lock reason', () => {
    const result = validateLimitTicket({
      ...base,
      side: 'sell',
      qty: '5',
      availableStack: 3,
    })
    expect(result.valid).toBe(false)
    expect(result.errors.qty).toContain('3')

    const locked = validateLimitTicket({
      ...base,
      side: 'sell',
      qty: '1',
      availableStack: 0,
      availableStackReason: 'Locked on Market until Sat, 20 Dec · 06:35 (42 min)',
    })
    expect(locked.valid).toBe(false)
    expect(locked.errors.qty).toBe(
      'You only have 0 available to sell — Locked on Market until Sat, 20 Dec · 06:35 (42 min).',
    )

    const ladderLocked = validateLadderTicket({
      sku: 'sku_1',
      side: 'sell',
      totalQty: '2',
      startPrice: '10.00',
      endPrice: '12.00',
      steps: '2',
      distribution: 'equal',
      manualQuantities: '',
      unique: false,
      selectedIds: [],
      availableStack: 0,
      availableStackReason: 'Locked on Market until Sat, 20 Dec · 06:35 (42 min)',
    })
    expect(ladderLocked.errors.totalQty).toContain('Locked on Market until')
  })
})

describe('validateMarketTicket', () => {
  it('builds a market request without price fields', () => {
    const result = validateMarketTicket({
      sku: 'sku_1',
      side: 'buy',
      qty: '3',
      unique: false,
      selectedIds: [],
      availableStack: null,
    })
    expect(result.valid).toBe(true)
    expect(result.request).toEqual({
      kind: 'market',
      side: 'buy',
      sku: 'sku_1',
      qty: 3,
      instance_ids: null,
      quote_id: null,
    })
  })

  it('passes through the stale-quote guard id', () => {
    const result = validateMarketTicket({
      sku: 'sku_1',
      side: 'buy',
      qty: '1',
      unique: false,
      selectedIds: [],
      availableStack: null,
      quoteId: 'quote-456',
    })
    expect(result.request?.quote_id).toBe('quote-456')
  })

  it('fills the right IOC confirm cap for buys and sells', () => {
    const buy = withMarketConfirm(
      {
        kind: 'market',
        side: 'buy',
        sku: 'sku_1',
        qty: 1,
        instance_ids: null,
      },
      950,
    )
    expect(buy.max_price_per_unit_cents).toBe(950)
    expect(buy.min_price_per_unit_cents).toBeNull()

    const sell = withMarketConfirm(
      {
        kind: 'market',
        side: 'sell',
        sku: 'sku_1',
        qty: 1,
        instance_ids: null,
      },
      900,
    )
    expect(sell.min_price_per_unit_cents).toBe(900)
    expect(sell.max_price_per_unit_cents).toBeNull()
  })
})

describe('validateIcebergTicket', () => {
  const base = {
    sku: 'sku_1',
    side: 'buy' as const,
    price: '10.00',
    qty: '5',
    tipQty: '2',
    unique: false,
    selectedIds: [] as string[],
    availableStack: null as number | null,
  }

  it('builds a valid iceberg request', () => {
    const result = validateIcebergTicket(base)
    expect(result.valid).toBe(true)
    expect(result.request).toMatchObject({
      kind: 'iceberg',
      price_cents: 1000,
      qty: 5,
      tip_qty: 2,
    })
  })

  it('rejects qty below 2, tip >= qty and invalid prices', () => {
    expect(validateIcebergTicket({ ...base, qty: '1', tipQty: '1' }).errors.qty).toBeTruthy()
    expect(validateIcebergTicket({ ...base, tipQty: '5' }).errors.tipQty).toBeTruthy()
    expect(validateIcebergTicket({ ...base, tipQty: '0' }).errors.tipQty).toBeTruthy()
    expect(validateIcebergTicket({ ...base, price: 'nope' }).errors.price).toBeTruthy()
  })
})

describe('validateLadderTicket', () => {
  const base = {
    sku: 'sku_1',
    side: 'buy' as const,
    totalQty: '6',
    startPrice: '10.00',
    endPrice: '12.50',
    steps: '3',
    distribution: 'equal' as const,
    manualQuantities: '',
    unique: false,
    selectedIds: [] as string[],
    availableStack: null as number | null,
  }

  it('builds a valid ladder request', () => {
    const result = validateLadderTicket(base)
    expect(result.valid).toBe(true)
    expect(result.request).toEqual({
      side: 'buy',
      sku: 'sku_1',
      total_qty: 6,
      start_price_cents: 1000,
      end_price_cents: 1250,
      steps: 3,
      distribution: 'equal',
      quantities: null,
      instance_ids: null,
    })
  })

  it('enforces step bounds and total quantity >= steps', () => {
    expect(validateLadderTicket({ ...base, steps: '1' }).errors.steps).toBeTruthy()
    expect(validateLadderTicket({ ...base, steps: '11' }).errors.steps).toBeTruthy()
    expect(validateLadderTicket({ ...base, totalQty: '2', steps: '3' }).errors.totalQty).toBeTruthy()
    expect(validateLadderTicket({ ...base, startPrice: '' }).errors.startPrice).toBeTruthy()
  })

  it('validates manual quantities length, values and sum', () => {
    const wrongLength = validateLadderTicket({
      ...base,
      distribution: 'manual',
      manualQuantities: '2, 4',
    })
    expect(wrongLength.errors.quantities).toContain('exactly 3')

    const wrongSum = validateLadderTicket({
      ...base,
      distribution: 'manual',
      manualQuantities: '1, 1, 1',
    })
    expect(wrongSum.errors.quantities).toContain('sum to the total')

    const ok = validateLadderTicket({
      ...base,
      distribution: 'manual',
      manualQuantities: '1, 2, 3',
    })
    expect(ok.valid).toBe(true)
    expect(ok.request?.quantities).toEqual([1, 2, 3])
  })

  it('derives total quantity and instance ids for unique sells', () => {
    const result = validateLadderTicket({
      ...base,
      side: 'sell',
      unique: true,
      selectedIds: ['i1', 'i2', 'i3'],
      totalQty: '6',
      steps: '2',
    })
    expect(result.valid).toBe(true)
    expect(result.request?.total_qty).toBe(3)
    expect(result.request?.instance_ids).toEqual(['i1', 'i2', 'i3'])
  })

  it('produces stable request keys', () => {
    expect(requestKey({ a: 1 })).toBe(requestKey({ a: 1 }))
    expect(requestKey({ a: 1 })).not.toBe(requestKey({ a: 2 }))
  })
})

describe('validateAdvancedTicket', () => {
  const base = {
    sku: 'sku_1',
    side: 'buy' as const,
    kind: 'stop_limit' as const,
    price: '12.00',
    triggerPrice: '11.00',
    triggerOn: 'last' as const,
    trailOffsetBps: '500',
    pegOffsetBps: '-100',
    maxPeggedOffsetBps: 500,
    qty: '2',
    unique: false,
    selectedIds: [] as string[],
    availableStack: null as number | null,
  }

  it('builds stop-limit requests with trigger and source', () => {
    const valid = validateAdvancedTicket(base)
    expect(valid.valid).toBe(true)
    expect(valid.request).toEqual({
      kind: 'stop_limit',
      side: 'buy',
      sku: 'sku_1',
      price_cents: 1200,
      qty: 2,
      trigger_price_cents: 1100,
      trigger_on: 'last',
      instance_ids: null,
    })
  })

  it('requires price and trigger for stop-limit and valid trigger for stop', () => {
    const missing = validateAdvancedTicket({ ...base, price: '', triggerPrice: '' })
    expect(missing.errors.price).toBeTruthy()
    expect(missing.errors.triggerPrice).toBeTruthy()
    const stop = validateAdvancedTicket({
      ...base,
      kind: 'stop',
      price: '',
      triggerOn: 'reference',
    })
    expect(stop.valid).toBe(true)
    expect(stop.request).toMatchObject({
      kind: 'stop',
      trigger_price_cents: 1100,
      trigger_on: 'reference',
      qty: 2,
    })
  })

  it('validates trailing stop bps bounds', () => {
    const zero = validateAdvancedTicket({
      ...base,
      kind: 'trailing_stop',
      price: '',
      trailOffsetBps: '0',
    })
    expect(zero.errors.trailOffsetBps).toBeTruthy()
    const huge = validateAdvancedTicket({ ...base, kind: 'trailing_stop', price: '', trailOffsetBps: '10001' })
    expect(huge.errors.trailOffsetBps).toBeTruthy()
    const ok = validateAdvancedTicket({ ...base, kind: 'trailing_stop', price: '', trailOffsetBps: '500' })
    expect(ok.valid).toBe(true)
    expect(ok.request).toMatchObject({ kind: 'trailing_stop', trail_offset_bps: 500 })
  })

  it('validates pegged offset sign and configured band', () => {
    const over = validateAdvancedTicket({ ...base, kind: 'pegged', price: '', pegOffsetBps: '600' })
    expect(over.errors.pegOffsetBps).toContain('±500')
    const notInt = validateAdvancedTicket({ ...base, kind: 'pegged', price: '', pegOffsetBps: '1.5' })
    expect(notInt.errors.pegOffsetBps).toBeTruthy()
    const ok = validateAdvancedTicket({ ...base, kind: 'pegged', price: '', pegOffsetBps: '-100' })
    expect(ok.valid).toBe(true)
    expect(ok.request).toMatchObject({ kind: 'pegged', peg_offset_bps: -100, qty: 2 })
  })

  it('requires owned instance selection for unique sells', () => {
    const noSelection = validateAdvancedTicket({
      ...base,
      side: 'sell',
      unique: true,
      selectedIds: [],
    })
    expect(noSelection.errors.instances).toBeTruthy()
    const ok = validateAdvancedTicket({
      ...base,
      side: 'sell',
      unique: true,
      selectedIds: ['i1', 'i2'],
    })
    expect(ok.valid).toBe(true)
    expect(ok.request?.instance_ids).toEqual(['i1', 'i2'])
    expect(ok.request?.qty).toBe(2)
  })
})
