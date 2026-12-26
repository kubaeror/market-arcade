import { describe, expect, it } from 'vitest'

import type { VaultItemSummary } from '../../api/types'
import {
  isBulkPurchasable,
  isBulkUnique,
  maxOrderableQty,
  variantLineFor,
  vaultCartLineKind,
  vaultOfferPricing,
  vaultVariantLine,
} from './vaultCardHelpers'

describe('vaultCardHelpers', () => {
  it('builds stable variant lines for stackable and unique items', () => {
    expect(variantLineFor({ stackable: true })).toBe('Stackable')
    expect(variantLineFor({ stackable: false, wear_name: 'Field-Tested', edition: 'stattrak' })).toBe(
      'Field-Tested · StatTrak™',
    )
    expect(variantLineFor({ stackable: false, wear_name: null, edition: null })).toBe('')
    expect(vaultVariantLine({ stackable: true })).toBe('Stackable')
    expect(
      vaultVariantLine({ stackable: false, bulk_purchasable: true, wear_name: null, edition: null }),
    ).toBe('Bulk')
    expect(
      vaultVariantLine({
        stackable: false,
        bulk_purchasable: true,
        wear_name: null,
        edition: 'stattrak',
      }),
    ).toBe('StatTrak™ · Bulk')
    expect(
      vaultVariantLine({
        stackable: false,
        bulk_purchasable: false,
        wear_name: 'Field-Tested',
        edition: 'normal',
      }),
    ).toBe('Field-Tested · Normal')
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

  it('prefers server effective promo_available_units over raw remaining_qty', () => {
    const item = {
      stock_units: 12,
      promo: { remaining_qty: 9, promo_available_units: 9 },
      promo_available_units: 2,
    } as VaultItemSummary
    expect(maxOrderableQty(item)).toBe(2)
    expect(
      maxOrderableQty({
        ...item,
        promo: { remaining_qty: 9, promo_available_units: 2 },
        promo_available_units: null,
      } as VaultItemSummary),
    ).toBe(2)
    expect(
      maxOrderableQty({
        ...item,
        stock_units: 0,
        promo: { remaining_qty: 9, promo_available_units: 0 },
        promo_available_units: 0,
      } as VaultItemSummary),
    ).toBe(0)
  })

  it('mirrors the server bulk_purchasable predicate for stackables and floatless uniques', () => {
    expect(isBulkPurchasable({ stackable: true, bulk_purchasable: true })).toBe(true)
    expect(isBulkPurchasable({ stackable: false, bulk_purchasable: true })).toBe(true)
    expect(isBulkPurchasable({ stackable: false, bulk_purchasable: false })).toBe(false)
    // Legacy payloads without the additive flag fall back to stackable.
    expect(isBulkPurchasable({ stackable: true })).toBe(true)
    expect(isBulkPurchasable({ stackable: false })).toBe(false)
    expect(isBulkUnique({ stackable: false, bulk_purchasable: true })).toBe(true)
    expect(isBulkUnique({ stackable: true, bulk_purchasable: true })).toBe(false)
    expect(vaultCartLineKind({ stackable: false, bulk_purchasable: true })).toBe('bulk')
    expect(vaultCartLineKind({ stackable: true, bulk_purchasable: true })).toBe('stack')
  })

  it('describes multi-offer ask ranges, offer counts and depth while falling back when absent', () => {
    expect(
      vaultOfferPricing({
        sale_cents: 100,
        offer_count: 3,
        ask_min_cents: 100,
        ask_max_cents: 300,
        offer_depth_units: 12,
      } as VaultItemSummary),
    ).toEqual({
      fromCents: 100,
      toCents: 300,
      offerCount: 3,
      depthUnits: 12,
      rangeLabel: '$1.00 – $3.00',
    })
    expect(
      vaultOfferPricing({
        sale_cents: 100,
        offer_count: 2,
        ask_min_cents: 100,
        ask_max_cents: 100,
        offer_depth_units: null,
      } as VaultItemSummary),
    ).toMatchObject({ rangeLabel: 'From $1.00', offerCount: 2, depthUnits: null })
    expect(vaultOfferPricing({ sale_cents: 100 } as VaultItemSummary)).toBeNull()
    expect(
      vaultOfferPricing({ sale_cents: 100, offer_count: 1, ask_min_cents: 100 } as VaultItemSummary),
    ).toBeNull()
    expect(
      vaultOfferPricing({
        sale_cents: 80,
        offer_count: 2,
        ask_min_cents: 95,
        ask_max_cents: 140,
        offer_depth_units: 2,
      } as VaultItemSummary),
    ).toEqual({
      fromCents: 95,
      toCents: 140,
      offerCount: 2,
      depthUnits: 2,
      rangeLabel: '$0.95 – $1.40',
    })
  })
})
