import { describe, expect, it } from 'vitest'

import type { VaultItemSummary } from '../../api/types'
import { maxOrderableQty, variantLineFor } from './vaultCardHelpers'

describe('vaultCardHelpers', () => {
  it('builds stable variant lines for stackable and unique items', () => {
    expect(variantLineFor({ stackable: true })).toBe('Stackable')
    expect(variantLineFor({ stackable: false, wear_name: 'Field-Tested', edition: 'stattrak' })).toBe(
      'Field-Tested · StatTrak™',
    )
    expect(variantLineFor({ stackable: false, wear_name: null, edition: null })).toBe('')
  })

  it('ignores promo remaining qty for non-tradable keys and returns stock units', () => {
    const key = {
      stock_units: 5,
      tradable: false,
      promo: { remaining_qty: 0 },
    } as VaultItemSummary
    expect(maxOrderableQty(key)).toBe(5)
    expect(maxOrderableQty({ ...key, tradable: undefined, stock_units: 2 })).toBe(0)
  })

  it('bounds orderable quantity by stock and promo remaining qty', () => {
    const item = { stock_units: 12 } as VaultItemSummary
    expect(maxOrderableQty(item)).toBe(12)
    expect(
      maxOrderableQty({
        ...item,
        promo: { remaining_qty: 4 },
      } as VaultItemSummary),
    ).toBe(4)
    expect(
      maxOrderableQty({
        ...item,
        stock_units: 2,
        promo: { remaining_qty: 9 },
      } as VaultItemSummary),
    ).toBe(2)
  })
})
