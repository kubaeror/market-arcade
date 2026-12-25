import { describe, expect, it } from 'vitest'

import type { CampaignItemView, PromoView, VaultItemSummary } from '../api/types'
import {
  campaignFallbackAvailableUnits,
  campaignPromoAvailableUnits,
  effectivePromoAvailableUnits,
  marketBestAskQty,
  marketBestAskQtyLabel,
  marketBestBidQty,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from './availability'

const promo: PromoView = {
  id: 'promo_1',
  kind: 'flash',
  sku: 'sticker-34_stack',
  discount_bps: 2_500,
  qty_limit: 20,
  qty_sold: 4,
  remaining_qty: 16,
  start_at_ms: 1,
  end_at_ms: 10_000,
  active: true,
  promo_available_units: 3,
}

describe('availability helpers', () => {
  it('formats Market best-ask quantity only when ask price and positive qty exist', () => {
    expect(marketBestAskQty({ best_ask_cents: 420, best_ask_qty: 1 })).toBe(1)
    expect(marketBestAskQty({ best_ask_cents: 420, best_ask_qty: 2 })).toBe(2)
    expect(marketBestAskQty({ best_ask_cents: 420, best_ask_qty: 0 })).toBeNull()
    expect(marketBestAskQty({ best_ask_cents: 420, best_ask_qty: null })).toBeNull()
    expect(marketBestAskQty({ best_ask_cents: null, best_ask_qty: 12 })).toBeNull()
    expect(marketBestAskQty({ best_ask_cents: 420 })).toBeNull()
  })

  it('formats Market ask and bid quantity labels with separators and no invented qty', () => {
    expect(marketBestAskQtyLabel({ best_ask_cents: 420, best_ask_qty: 1 })).toBe(
      '1 available at best ask $4.20',
    )
    expect(marketBestAskQtyLabel({ best_ask_cents: 420, best_ask_qty: 12_500 })).toBe(
      '12,500 available at best ask $4.20',
    )
    expect(marketBestAskQtyLabel({ best_ask_cents: 420, best_ask_qty: 0 })).toBeNull()
    expect(marketBestAskQtyLabel({ best_ask_cents: 420 })).toBeNull()
    expect(marketBestBidQty({ best_bid_cents: 100, best_bid_qty: 7 })).toBe(7)
    expect(marketBestBidQty({ best_bid_cents: null, best_bid_qty: 7 })).toBeNull()
  })

  it('uses effective promo_available_units instead of raw remaining_qty', () => {
    const item = {
      tradable: true,
      stock_units: 3,
      promo,
      promo_available_units: 3,
    } as VaultItemSummary
    expect(effectivePromoAvailableUnits(item)).toBe(3)
    expect(promoAvailabilityText(3, 20)).toBe('3 of 20 left at promo price')
    expect(promoAvailabilityText(0, 20)).toBe('Promo sold out')
    expect(promoAvailabilityText(null, 20)).toBeNull()
    expect(promoAvailabilityText(1)).toBe('1 left at promo price')
    expect(promoAvailabilityLabel('3 of 20 left at promo price', 420)).toBe(
      '3 of 20 left at promo price — $4.20 each',
    )
  })

  it('ignores promos on non-tradable keys and has a conservative legacy fallback', () => {
    expect(
      effectivePromoAvailableUnits({
        tradable: false,
        stock_units: 99,
        promo,
        promo_available_units: 99,
      } as VaultItemSummary),
    ).toBeNull()
    expect(
      effectivePromoAvailableUnits({
        tradable: true,
        stock_units: 2,
        promo: { ...promo, promo_available_units: undefined },
      } as VaultItemSummary),
    ).toBe(2)
  })

  it('bounds campaign promo availability and handles sold-out/no-promo rows', () => {
    const base = {
      promo_id: 'promo_1',
      promo_remaining: 9,
      stock_units: 12,
      promo_available_units: 2,
    } as CampaignItemView
    expect(campaignPromoAvailableUnits(base)).toBe(2)
    expect(campaignPromoAvailableUnits({ ...base, promo_available_units: 0 })).toBe(0)
    expect(campaignPromoAvailableUnits({ ...base, promo_id: null })).toBeNull()
    expect(campaignPromoAvailableUnits({ ...base, tradable: false })).toBeNull()
    expect(
      campaignPromoAvailableUnits({
        ...base,
        promo_available_units: undefined,
      }),
    ).toBe(9)
  })

  it('uses stock-capped campaign fallback and formats large Vault promo quantities', () => {
    const legacyItems = [
      {
        promo_id: 'promo_1',
        stock_units: 12,
        promo_remaining: 30,
      },
      {
        promo_id: 'promo_2',
        stock_units: 5,
        promo_remaining: 4,
      },
      {
        promo_id: 'promo_key',
        stock_units: 99,
        promo_remaining: 99,
        tradable: false,
      },
    ] as CampaignItemView[]
    expect(campaignFallbackAvailableUnits(legacyItems)).toBe(16)
    expect(campaignFallbackAvailableUnits([{ ...legacyItems[0], promo_id: null }])).toBeNull()
    expect(promoAvailabilityText(12_500, 20_000)).toBe(
      '12,500 of 20,000 left at promo price',
    )
  })
})
