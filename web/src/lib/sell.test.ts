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

  it('omits raw floats for floatless inventory candidates', () => {
    const candidate = sellCandidateFromInventory({
      kind: 'instance',
      id: 'inst_1',
      sku: 'knife-vanilla_fn_normal',
      name: '★ Knife',
      image: 'knife.png',
      rarity_color: '#eb4b4b',
      qty: 1,
      unit_value_cents: 10_000,
      edition: null,
      wear_name: null,
      float_micro: 0,
      floatless: true,
      locked: false,
      status: 'available',
    } as unknown as InventoryItem)
    expect(candidate.variantLine).not.toContain('0.0000')
  })

  it('preserves the promo-purchase marker so capped buyback is explained', () => {
    const candidate = sellCandidateFromInventory({
      kind: 'stack',
      id: 'stk_promo',
      sku: 'crate-1_stack',
      name: 'Promo Case',
      image: 'case.png',
      rarity_color: '#4b69ff',
      qty: 2,
      unit_value_cents: 100,
      edition: null,
      wear_name: null,
      float_micro: null,
      locked: false,
      status: 'available',
      promo_purchase: true,
    } as unknown as InventoryItem)
    expect(candidate.promoPurchase).toBe(true)
  })

  it('maps the server inventory buyback quote into buybackCents for sell ordering', () => {
    const candidate = sellCandidateFromInventory({
      kind: 'instance',
      id: 'inst_buyback',
      sku: 'skin-ak-redline_ft_normal',
      name: 'AK-47 | Redline',
      image: 'ak.png',
      rarity_color: '#8847ff',
      qty: 1,
      unit_value_cents: 1_000,
      buyback_cents: 321,
      edition: 'normal',
      wear_name: 'Field-Tested',
      float_micro: 123_456,
      locked: false,
      status: 'available',
    } as unknown as InventoryItem)
    expect(candidate.buybackCents).toBe(321)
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


describe('sellCandidateFromInventory platform scope', () => {
  const now = 1_766_210_000_000
  const unlock = now + 120_000
  it('allows Market-only locks for Vault sell and blocks Vault/Trade locks, legacy locks and listings', () => {
    const base = {
      kind: 'stack',
      id: 'stk_1',
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      image: 'sticker.png',
      rarity_color: '#4b69ff',
      qty: 2,
      unit_value_cents: 100,
      edition: null,
      wear_name: null,
      float_micro: null,
      locked: false,
      status: 'available',
    } as unknown as InventoryItem
    const marketLocked = sellCandidateFromInventory({
      ...base,
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    expect(marketLocked.locked).toBe(false)
    expect(marketLocked.lockedMarket).toBe(true)
    expect(marketLocked.lockedNonMarket).toBe(false)
    expect(marketLocked.unlockAtMs).toBe(unlock)

    const vaultLocked = sellCandidateFromInventory({
      ...base,
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    expect(vaultLocked.locked).toBe(true)
    expect(vaultLocked.lockedNonMarket).toBe(true)

    const legacyLocked = sellCandidateFromInventory({ ...base, locked: true, unlock_at_ms: unlock, status: 'locked' })
    expect(legacyLocked.locked).toBe(true)

    const listed = sellCandidateFromInventory({ ...base, status: 'listed' })
    expect(listed.locked).toBe(true)
  })
})
