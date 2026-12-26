import { describe, expect, it } from 'vitest'

import { ApiError } from '../api/client'
import type { ShopCatalogItem, ShopTradePreview } from '../api/types'
import {
  buildShopTradeRequest,
  cardFromShopItem,
  isShopRevalidatable,
  newShopIdempotencyKey,
  shopChangeText,
  shopErrorDetails,
  shopIssueLabel,
  shopNoPayoutWarning,
  shopPreviewWarnings,
  shopItemBulkPurchasable,
  shopPromoEffectiveUnits,
  shopPromoText,
  shopVariantLine,
  snapshotFromPreview,
  type ShopExpectationSnapshot,
} from './shop'

const promoItem: ShopCatalogItem = {
  sku: 'sticker-103_stack',
  base_id: 'sticker-103',
  name: 'Sticker | High',
  base_name: 'Sticker | High',
  image: 'sticker-103.png',
  category: 'stickers',
  category_name: 'Stickers',
  rarity: 'rarity_rare',
  rarity_name: 'High Grade',
  rarity_color: '#4b69ff',
  collection: null,
  collection_name: null,
  wear: null,
  wear_name: null,
  edition: null,
  edition_name: null,
  stackable: true,
  floatless: false,
  bulk_purchasable: true,
  kind: 'stackable',
  reference_price_cents: 2000,
  fvm_cents: 1500,
  normal_sale_cents: 2000,
  sale_cents: 1200,
  discount_vs_reference_bps: 4000,
  promo_savings_cents: 800,
  promo: {
    id: 'promo_1',
    kind: 'scheduled',
    sku: 'sticker-103_stack',
    discount_bps: 4000,
    qty_limit: 10,
    qty_sold: 7,
    remaining_qty: 3,
    start_at_ms: 0,
    end_at_ms: 4_600_000,
    active: true,
    promo_available_units: 3,
  },
  promo_id: 'promo_1',
  promo_discount_bps: 4000,
  promo_end_at_ms: 4_600_000,
  promo_ends_in_ms: 3_600_000,
  promo_remaining_qty: 3,
  promo_qty_limit: 10,
  promo_available_units: 3,
  stock_units: 5,
  purchasable_stock_units: 5,
  effective_available_units: 3,
  in_stock: true,
  delivery_lock_ms: 1_800_000,
  tradable: true,
}

const floatlessItem: ShopCatalogItem = {
  ...promoItem,
  sku: 'knife-vanilla_fn_normal',
  base_id: 'knife-vanilla',
  name: '★ Knife',
  base_name: '★ Knife',
  image: 'knife.png',
  category: 'knives',
  category_name: 'Knives',
  rarity: 'rarity_ancient_weapon',
  rarity_name: 'Covert',
  rarity_color: '#eb4b4b',
  kind: 'unique_skin_variant',
  stackable: false,
  floatless: true,
  bulk_purchasable: true,
  wear: null,
  wear_name: null,
  edition: null,
  edition_name: null,
  normal_sale_cents: 12_000,
  sale_cents: 10_000,
  discount_vs_reference_bps: 1_667,
  promo_savings_cents: 0,
  promo: null,
  promo_id: null,
  promo_discount_bps: null,
  promo_end_at_ms: null,
  promo_ends_in_ms: null,
  promo_remaining_qty: null,
  promo_qty_limit: null,
  promo_available_units: null,
  stock_units: 5,
  purchasable_stock_units: 5,
  effective_available_units: 5,
  in_stock: true,
}

const preview: ShopTradePreview = {
  revision: 1,
  world_time_ms: 1_000_000,
  valid: true,
  can_execute: true,
  all_available: true,
  sufficient_balance: true,
  give_lines: [],
  receive_lines: [],
  changed_lines: [],
  issues: [],
  give_value_cents: 100,
  receive_value_cents: 1200,
  promo_savings_cents: 800,
  required_topup_cents: 1100,
  excess_give_value_cents: 0,
  give_exceeds_receive: false,
  wallet_vault_cents: 100_000,
  vault_balance_after_cents: 98_900,
  shortfall_cents: 0,
  give_item_count: 1,
  receive_item_count: 1,
}

describe('shop naming helpers', () => {
  it('resolves change and issue labels from payload names or the caller map without raw SKUs', () => {
    const change = {
      index: 0,
      sku: 'sticker-34_stack',
      display_name: 'Sticker | Banana',
      instance_id: null,
      expected_unit_price_cents: 100,
      current_unit_price_cents: 120,
      available: 2,
      reason: 'price_changed',
      message: 'Price for sticker-34_stack changed to 120 cents',
    }
    expect(shopChangeText(change)).toBe('Sticker | Banana: price changed from $1.00 to $1.20')
    expect(
      shopChangeText(
        { ...change, display_name: null } as never,
        (sku: string) => (sku === 'sticker-34_stack' ? 'Sticker | Banana' : undefined),
      ),
    ).toBe('Sticker | Banana: price changed from $1.00 to $1.20')
    expect(
      shopIssueLabel(
        { code: 'out_of_stock', message: 'raw', sku: 'sticker-34_stack', display_name: null },
        (sku: string) => (sku === 'sticker-34_stack' ? 'Sticker | Banana' : undefined),
      ),
    ).toBe('Sticker | Banana is out of stock.')
    expect(
      shopIssueLabel(
        {
          code: 'shop_trade_conflict',
          message: 'Price for sticker-34_stack changed to 1300 cents',
        },
        () => undefined,
      ),
    ).toBe('Prices, totals, promo or stock changed. Review the updated quote before confirming.')
  })
})

describe('shop helpers', () => {
  it('adapts shop catalog items to CS.MONEY cards with promo/stock fields', () => {
    const card = cardFromShopItem(promoItem)
    expect(card).toMatchObject({
      kind: 'stack',
      sku: 'sticker-103_stack',
      name: 'Sticker | High',
      price_cents: 1200,
      reference_price_cents: 2000,
      discount_vs_reference_bps: 4000,
      below_steam: true,
      locked: false,
      promo_purchase: true,
    })
    const soldOut = cardFromShopItem({
      ...promoItem,
      in_stock: false,
      effective_available_units: 0,
      promo: null,
      promo_id: null,
    })
    expect(soldOut.locked).toBe(true)
    expect(soldOut.below_steam).toBe(false)
  })

  it('adapts floatless bulk items as quantity cards instead of instance cards', () => {
    expect(shopItemBulkPurchasable(floatlessItem)).toBe(true)
    expect(shopVariantLine(floatlessItem)).toBe('Bulk')
    const card = cardFromShopItem(floatlessItem)
    expect(card).toMatchObject({
      kind: 'bulk',
      instance_id: null,
      float_micro: null,
      floatless: true,
      price_cents: 10_000,
    })
    expect(shopItemBulkPurchasable(promoItem)).toBe(true)
    expect(shopItemBulkPurchasable({ stackable: false, bulk_purchasable: false })).toBe(false)
    expect(shopVariantLine({ ...floatlessItem, stackable: true, floatless: false, bulk_purchasable: true })).toBe(
      'Stackable',
    )
  })

  it('keys and sends bulk floatless receive lines by SKU + qty', () => {
    const give = { instances: [], stacks: [{ sku: 'sticker-34_stack', qty: 2 }] }
    const picks = [{ sku: floatlessItem.sku, qty: 3, expectedUnitPriceCents: 10_000 }]
    const snapshot = snapshotFromPreview(
      {
        ...preview,
        receive_lines: [
          {
            index: 0,
            kind: 'bulk',
            instance_id: null,
            sku: floatlessItem.sku,
            qty: 3,
            valid: true,
            reason: null,
            available: 5,
            stock_units: 5,
            normal_unit_price_cents: 12_000,
            unit_price_cents: 10_000,
            promo_savings_cents: 0,
            line_total_cents: 30_000,
            promo: null,
            promo_id: null,
            promo_discount_bps: null,
            promo_end_at_ms: null,
            promo_remaining_qty: null,
            promo_qty_limit: null,
            promo_available_units: null,
          },
        ],
      },
      'terms',
      null,
    )
    expect(snapshot.linePrices).toEqual({ [`stack:${floatlessItem.sku}`]: 10_000 })
    const request = buildShopTradeRequest({
      give,
      stacks: picks,
      instances: [],
      snapshot,
    })
    expect(request.receive_items).toEqual([
      { sku: floatlessItem.sku, qty: 3, expected_unit_price_cents: 10_000 },
    ])
  })

  it('uses effective server promo units instead of raw remaining counters', () => {
    const capped = {
      ...promoItem,
      promo_available_units: 2,
      promo: { ...promoItem.promo!, remaining_qty: 99, promo_available_units: 2 },
      stock_units: 5,
    }
    expect(shopPromoEffectiveUnits(capped)).toBe(2)
    expect(shopPromoText(capped)).toBe('2 of 10 left at promo price')
    expect(shopPromoText({ ...capped, promo_available_units: 0 })).toBe('Promo sold out')
    expect(shopPromoText({ ...capped, promo: null })).toBeNull()
  })

  it('builds requests with per-line expectations and matching snapshot totals', () => {
    const give = { instances: ['inst_b', 'inst_a'], stacks: [{ sku: 'sticker-34_stack', qty: 2 }] }
    const stacks = [
      { sku: 'sticker-103_stack', qty: 2, expectedUnitPriceCents: 1200 },
      { sku: 'sticker-34_stack', qty: 1, expectedUnitPriceCents: 33 },
    ]
    const instances = [
      {
        sku: 'skin-x_fn_normal',
        instance_id: 'inst_house_1',
        expectedUnitPriceCents: 56_400,
        sale_cents: 56_400,
        float_micro: 67_300,
        wear: 'fn',
        pattern_label: null,
      },
    ]
    const snapshot: ShopExpectationSnapshot = {
      termsKey: JSON.stringify({
        give_instances: ['inst_a', 'inst_b'],
        give_stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
        receive_stacks: [
          { sku: 'sticker-103_stack', qty: 2 },
          { sku: 'sticker-34_stack', qty: 1 },
        ],
        receive_instances: [{ instance_id: 'inst_house_1', sku: 'skin-x_fn_normal' }],
      }),
      linePrices: {
        'stack:sticker-103_stack': 1150,
        'stack:sticker-34_stack': 33,
        'instance:inst_house_1': 56_400,
      },
      giveValueCents: 54,
      receiveValueCents: 58_734,
      topupCents: 58_680,
    }
    const request = buildShopTradeRequest({ give, stacks, instances, snapshot })
    expect(request).toEqual({
      give_instances: ['inst_a', 'inst_b'],
      give_stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
      receive_items: [
        { sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1150 },
        { sku: 'sticker-34_stack', qty: 1, expected_unit_price_cents: 33 },
        { instance_id: 'inst_house_1', qty: 1, expected_unit_price_cents: 56_400 },
      ],
      expected_give_value_cents: 54,
      expected_receive_value_cents: 58_734,
      expected_topup_cents: 58_680,
    })
    const mismatched = buildShopTradeRequest({
      give,
      stacks,
      instances,
      snapshot: { ...snapshot, termsKey: 'other' },
    })
    expect(mismatched.expected_give_value_cents).toBeUndefined()
    expect(mismatched.receive_items[0]?.expected_unit_price_cents).toBe(1150)
  })

  it('derives a clean snapshot from preview receive lines', () => {
    const snapshot = snapshotFromPreview(
      {
        ...preview,
        receive_lines: [
          {
            index: 0,
            kind: 'stack',
            instance_id: null,
            sku: 'sticker-103_stack',
            qty: 2,
            valid: true,
            reason: null,
            available: 3,
            stock_units: 5,
            normal_unit_price_cents: 2000,
            unit_price_cents: 1200,
            promo_savings_cents: 1600,
            line_total_cents: 2400,
            promo: null,
            promo_id: null,
            promo_discount_bps: null,
            promo_end_at_ms: null,
            promo_remaining_qty: null,
            promo_qty_limit: null,
            promo_available_units: null,
          },
        ],
      },
      'terms',
      null,
    )
    expect(snapshot).toEqual({
      termsKey: 'terms',
      linePrices: { 'stack:sticker-103_stack': 1200 },
      giveValueCents: 100,
      receiveValueCents: 1200,
      topupCents: 1100,
    })
  })

  it('drops removed SKUs from snapshot line prices when rebuilding from preview', () => {
    const previous: ShopExpectationSnapshot = {
      termsKey: 'terms',
      linePrices: {
        'stack:sticker-103_stack': 1_200,
        'stack:sticker-removed_stack': 900,
      },
      giveValueCents: 100,
      receiveValueCents: 2_100,
      topupCents: 2_000,
    }
    const snapshot = snapshotFromPreview(
      {
        ...preview,
        receive_lines: [
          {
            index: 0,
            kind: 'stack',
            instance_id: null,
            sku: 'sticker-103_stack',
            qty: 2,
            valid: true,
            reason: null,
            available: 3,
            stock_units: 5,
            normal_unit_price_cents: 2000,
            unit_price_cents: 1300,
            promo_savings_cents: 1400,
            line_total_cents: 2600,
            promo: null,
            promo_id: null,
            promo_discount_bps: null,
            promo_end_at_ms: null,
            promo_remaining_qty: null,
            promo_qty_limit: null,
            promo_available_units: null,
          },
        ],
        changed_lines: [],
      },
      'terms',
      previous,
    )
    expect(snapshot.linePrices).toEqual({ 'stack:sticker-103_stack': 1300 })
    expect(snapshot.linePrices['stack:sticker-removed_stack']).toBeUndefined()
  })

  it('formats blockers, changed lines, issues and typed errors', () => {
    const noPayout = shopNoPayoutWarning({
      ...preview,
      give_exceeds_receive: true,
      give_value_cents: 5000,
      receive_value_cents: 1200,
      excess_give_value_cents: 3800,
    })
    expect(noPayout).toContain('No payout')
    expect(noPayout).toContain('never pays cash or Vault Balance')
    const warnings = shopPreviewWarnings({
      ...preview,
      give_exceeds_receive: true,
      give_value_cents: 5000,
      receive_value_cents: 1200,
      sufficient_balance: false,
      shortfall_cents: 500,
      required_topup_cents: 1100,
      changed_lines: [
        {
          index: 0,
          sku: 'sticker-103_stack',
          instance_id: null,
          expected_unit_price_cents: 1200,
          current_unit_price_cents: 1300,
          available: 3,
          reason: 'price_changed',
          message: 'price changed',
        },
      ],
    })
    expect(warnings).toHaveLength(3)
    expect(isShopRevalidatable({ changed_lines: preview.changed_lines })).toBe(false)
    expect(
      isShopRevalidatable({
        changed_lines: [
          {
            index: 0,
            sku: 'sticker-103_stack',
            instance_id: null,
            expected_unit_price_cents: 1200,
            current_unit_price_cents: 1300,
            available: 3,
            reason: 'price_changed',
            message: 'price changed',
          },
        ],
      }),
    ).toBe(true)
    expect(
      shopChangeText({
        index: 0,
        sku: 'sticker-103_stack',
        instance_id: null,
        expected_unit_price_cents: 1200,
        current_unit_price_cents: 1300,
        available: 3,
        reason: 'price_changed',
        message: 'price changed',
      }),
    ).toContain('price changed from $12.00 to $13.00')
    expect(
      shopChangeText({
        index: 1,
        sku: 'total',
        instance_id: null,
        expected_unit_price_cents: 1200,
        current_unit_price_cents: 1300,
        available: 0,
        reason: 'total_changed',
        message: 'total changed',
      }),
    ).toBe('Shop total changed from $12.00 to $13.00')
    expect(shopIssueLabel({ code: 'insufficient_shop_value', message: 'raw' })).toContain(
      'no payout',
    )
    expect(shopIssueLabel({ code: 'out_of_stock', message: 'raw', sku: 'sticker-103_stack' })).toContain(
      'out of stock',
    )
  })

  it('maps typed shop errors and generates valid idempotency keys', () => {
    expect(
      shopErrorDetails(
        new ApiError(409, 'shop_trade_conflict', 'conflict', {
          changed_lines: [],
        }),
      ),
    ).toMatchObject({ title: 'Shop trade conflict', code: 'shop_trade_conflict' })
    expect(
      shopErrorDetails(
        new ApiError(400, 'insufficient_funds', 'short', {
          required_cents: 2500,
          available_cents: 1000,
        }),
      ),
    ).toMatchObject({
      title: 'Not enough Vault Balance',
      message: 'Vault Balance $10.00 cannot cover the $25.00 top-up. Market Balance is never used.',
    })
    expect(
      shopErrorDetails(new ApiError(409, 'insufficient_shop_value', 'excess')),
    ).toMatchObject({ title: 'No payout on shop trades' })
    expect(
      shopErrorDetails(new ApiError(409, 'idempotency_key_reused', 'reused')),
    ).toMatchObject({ title: 'Request key reused' })
    const key = newShopIdempotencyKey()
    expect(key).toMatch(/^shop-[A-Za-z0-9-]+$/)
    expect(key.length).toBeGreaterThan(8)
    expect(key.length).toBeLessThanOrEqual(128)
    expect(key).not.toMatch(/\s/)
  })
})
