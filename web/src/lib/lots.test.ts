import { describe, expect, it } from 'vitest'

import type { LotItemView } from '../api/types'
import { groupLotItems, lotSellerLabel, lotSourceFirmLabel } from './lots'

function item(overrides: Partial<LotItemView>): LotItemView {
  return {
    kind: 'stack',
    sku: 'sticker',
    instance_id: null,
    qty: 1,
    fvm_cents: 100,
    ...overrides,
  } as LotItemView
}

describe('lot grouping and seller labels', () => {
  it('groups stack and instance rows, sums qty/FVM and sorts by FVM desc', () => {
    const grouped = groupLotItems([
      item({ kind: 'stack', sku: 'a', qty: 2, fvm_cents: 100 }),
      item({ kind: 'stack', sku: 'a', qty: 3, fvm_cents: 200 }),
      item({ kind: 'instance', sku: 'b', instance_id: 'i1', qty: 1, fvm_cents: 500 }),
    ])
    expect(grouped).toEqual([
      { key: 'instance:i1', sku: 'b', kind: 'instance', qty: 1, fvmCents: 500, positions: 1 },
      { key: 'stack:a', sku: 'a', kind: 'stack', qty: 5, fvmCents: 300, positions: 2 },
    ])
  })

  it('labels profile, bot, contact and liquidation sellers consistently', () => {
    expect(lotSellerLabel({ owner_id: 'x', owner_profile_id: 'p_1' }, 'p_1')).toBe('You')
    expect(lotSellerLabel({ owner_id: 'x', owner_profile_id: 'p_2' }, 'p_1')).toBe('Trader')
    expect(
      lotSellerLabel({ owner_id: 'x', owner_profile_id: 'p_2' }, 'p_1', {
        names: new Map([['p_2', 'Bob']]),
      }),
    ).toBe('Bob')
    expect(lotSellerLabel({ owner_id: 'bot_elias_ward', owner_profile_id: null }, 'p_1')).toBe(
      'Firm desk',
    )
    expect(lotSellerLabel({ owner_id: 'contact_iris_chen', owner_profile_id: null }, 'p_1')).toBe(
      'Contact',
    )
    expect(
      lotSellerLabel({ owner_id: 'bot_elias_ward', owner_profile_id: null }, 'p_1', {
        names: new Map([['bot_elias_ward', 'Elias Ward Capital']]),
      }),
    ).toBe('Elias Ward Capital')
    expect(lotSourceFirmLabel('', 'Owner')).toBe('Owner')
    expect(lotSourceFirmLabel('liquidation:bot_bank_firm', 'Owner')).toBe('Bank firm')
    expect(lotSourceFirmLabel('liquidation', 'Owner')).toBe('Owner')
  })
})
