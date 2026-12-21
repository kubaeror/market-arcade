import { describe, expect, it } from 'vitest'

import type { CheckoutPreviewResponse } from '../api/types'
import {
  addInstanceLine,
  addStackLine,
  buildBuyNowRequest,
  buildCheckoutRequest,
  cartEstimatedTotalCents,
  cartTotalUnits,
  clampCartQty,
  previewNeedsConflictReview,
  remainingAfterCents,
  removeCartLine,
  updateCartLineQty,
  type VaultCartLine,
} from './vaultCart'

const stackLine = (overrides: Partial<VaultCartLine> = {}): VaultCartLine => ({
  id: 'vc_1',
  kind: 'stack',
  sku: 'sticker-34_stack',
  instanceId: null,
  qty: 2,
  name: 'Sticker | Banana',
  image: 'sticker-34.png',
  rarityColor: '#4b69ff',
  variantLine: 'Stackable',
  unitPriceCents: 37,
  stockLimit: 5,
  promoId: null,
  ...overrides,
})

const instanceLine = (overrides: Partial<VaultCartLine> = {}): VaultCartLine => ({
  id: 'vi_1',
  kind: 'instance',
  sku: 'skin-ak-redline_ft_normal',
  instanceId: 'inst_0001',
  qty: 1,
  name: 'AK-47 | Redline',
  image: 'skin-ak.png',
  rarityColor: '#4b69ff',
  variantLine: 'Field-Tested · 0.1519',
  unitPriceCents: 2_500,
  stockLimit: 1,
  promoId: null,
  ...overrides,
})

function preview(overrides: Partial<CheckoutPreviewResponse> = {}): CheckoutPreviewResponse {
  return {
    revision: 3,
    world_time_ms: 1_766_210_000_000,
    lines: [],
    changed_lines: [],
    total_cents: 74,
    expected_total_cents: 74,
    total_changed: false,
    all_available: true,
    balance_cents: 1_000,
    sufficient: true,
    shortfall_cents: 0,
    item_count: 2,
    requires_confirmation: false,
    ...overrides,
  }
}

describe('cart quantity bounds', () => {
  it('clamps to min/max and normalizes non-finite input', () => {
    expect(clampCartQty(0, 1, 5)).toBe(1)
    expect(clampCartQty(9, 1, 5)).toBe(5)
    expect(clampCartQty(3.4, 1, 5)).toBe(3)
    expect(clampCartQty(Number.NaN, 1, 5)).toBe(1)
  })

  it('bounds stack lines by stock and updates quantities safely', () => {
    const added = addStackLine([], {
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      image: 'sticker-34.png',
      rarityColor: '#4b69ff',
      unitPriceCents: 37,
      stockLimit: 3,
      qty: 2,
    })
    expect(added).toHaveLength(1)
    expect(added[0].qty).toBe(2)

    const merged = addStackLine(added, {
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      image: 'sticker-34.png',
      rarityColor: '#4b69ff',
      unitPriceCents: 37,
      stockLimit: 3,
      qty: 5,
    })
    expect(merged).toHaveLength(1)
    expect(merged[0].qty).toBe(3)
    expect(merged[0].id).toBe(added[0].id)

    const lowered = updateCartLineQty(merged, merged[0].id, 99, 4)
    expect(lowered[0].qty).toBe(4)
    const floored = updateCartLineQty(merged, merged[0].id, 0)
    expect(floored[0].qty).toBe(1)
  })

  it('does not add stack lines with zero stock and keeps instance quantity fixed at 1', () => {
    const none = addStackLine([], {
      sku: 'empty_stack',
      name: 'Empty',
      image: '',
      rarityColor: '#fff',
      unitPriceCents: 10,
      stockLimit: 0,
      qty: 1,
    })
    expect(none).toHaveLength(0)

    const first = addInstanceLine([], {
      sku: 'skin-ak-redline_ft_normal',
      instanceId: 'inst_0001',
      name: 'AK-47 | Redline',
      image: 'skin-ak.png',
      rarityColor: '#4b69ff',
      unitPriceCents: 2_500,
    })
    expect(first[0].qty).toBe(1)
    const duplicate = addInstanceLine(first, {
      sku: 'skin-ak-redline_ft_normal',
      instanceId: 'inst_0001',
      name: 'AK-47 | Redline',
      image: 'skin-ak.png',
      rarityColor: '#4b69ff',
      unitPriceCents: 2_500,
    })
    expect(duplicate).toHaveLength(1)
    expect(updateCartLineQty(first, first[0].id, 5)[0].qty).toBe(1)
  })

  it('removes lines and sums display totals', () => {
    const lines = [stackLine(), instanceLine()]
    expect(cartTotalUnits(lines)).toBe(3)
    expect(cartEstimatedTotalCents(lines)).toBe(37 * 2 + 2_500)
    expect(removeCartLine(lines, 'vc_1')).toHaveLength(1)
  })
})

describe('checkout request building and conflict state', () => {
  it('builds stack and instance lines with expected prices and total', () => {
    const lines = [stackLine({ qty: 2 }), instanceLine()]
    const request = buildCheckoutRequest(lines)
    expect(request).toEqual({
      items: [
        { sku: 'sticker-34_stack', qty: 2, expected_unit_price_cents: 37 },
        { instance_id: 'inst_0001', qty: 1, expected_unit_price_cents: 2_500 },
      ],
      expected_total_cents: 2_574,
      accept_changed: false,
    })
    expect(buildCheckoutRequest(lines, { acceptChanged: true, expectedTotalCents: 2_600 }).accept_changed).toBe(true)
  })

  it('builds single-line quick-buy requests for stacks and instances', () => {
    expect(
      buildBuyNowRequest({ sku: 'sticker-34_stack', qty: 3, unitPriceCents: 37 }),
    ).toEqual({
      items: [{ sku: 'sticker-34_stack', qty: 3, expected_unit_price_cents: 37 }],
      expected_total_cents: 111,
      accept_changed: false,
    })
    expect(
      buildBuyNowRequest({ sku: 'skin-ak', instanceId: 'inst_1', qty: 9, unitPriceCents: 2_500 }),
    ).toEqual({
      items: [{ instance_id: 'inst_1', qty: 1, expected_unit_price_cents: 2_500 }],
      expected_total_cents: 2_500,
      accept_changed: false,
    })
  })

  it('flags previews that require conflict review', () => {
    expect(previewNeedsConflictReview(null)).toBe(false)
    expect(previewNeedsConflictReview(preview())).toBe(false)
    expect(previewNeedsConflictReview(preview({ requires_confirmation: true }))).toBe(true)
    expect(previewNeedsConflictReview(preview({ total_changed: true }))).toBe(true)
    expect(previewNeedsConflictReview(preview({ all_available: false }))).toBe(true)
    expect(
      previewNeedsConflictReview(
        preview({
          changed_lines: [
            {
              index: 0,
              sku: 'sticker-34_stack',
              instance_id: null,
              expected_unit_price_cents: 36,
              current_unit_price_cents: 37,
              available: 24,
              reason: 'price_changed',
              message: 'Price changed from $0.36 to $0.37',
            },
          ],
        }),
      ),
    ).toBe(true)
    expect(remainingAfterCents(1_000, 2_574)).toBe(-1_574)
  })
})
