import { describe, expect, it } from 'vitest'

import type { InventoryItem } from '../api/types'
import { sellCandidateFromInventory, sellToVaultCtaLabel } from './sell'

describe('sellCandidateFromInventory', () => {
  it('marks explicit tradable:false candidates non-tradable and defaults missing flags to tradable', () => {
    const base = {
      kind: 'stack',
      id: 'stk_1',
      sku: 'key-cs20_stack',
      name: 'CS20 Case Key',
      image: 'key.png',
      rarity_color: '#b0c3d9',
      qty: 2,
      unit_value_cents: 250,
      edition: null,
      wear_name: null,
      float_micro: null,
      locked: false,
      status: 'available',
    } as unknown as InventoryItem
    expect(sellCandidateFromInventory(base).tradable).toBe(true)
    expect(sellCandidateFromInventory({ ...base, tradable: false }).tradable).toBe(false)
  })
})

describe('sellToVaultCtaLabel', () => {
  it('never flashes a zero-item or zero-dollar CTA while quoting', () => {
    expect(sellToVaultCtaLabel({ selectedCount: 0, blocked: false, previewLoading: false })).toBe(
      'Select items to sell',
    )
    expect(sellToVaultCtaLabel({ selectedCount: 2, blocked: false, previewLoading: true })).toBe(
      'Quoting 2 items…',
    )
    expect(
      sellToVaultCtaLabel({
        selectedCount: 1,
        blocked: false,
        previewLoading: true,
      }),
    ).toBe('Quoting 1 item…')
    expect(sellToVaultCtaLabel({ selectedCount: 2, blocked: true, previewLoading: false })).toBe(
      'Vault is not buying',
    )
    expect(
      sellToVaultCtaLabel({
        selectedCount: 2,
        blocked: false,
        previewLoading: false,
        previewItemCount: 2,
        previewTotalCents: 1_250,
      }),
    ).toBe('Sell 2 items · $12.50')
    expect(sellToVaultCtaLabel({ selectedCount: 2, blocked: false, previewLoading: false })).toBe(
      'Sell 2 items',
    )
  })
})
