import { describe, expect, it } from 'vitest'

import type { CheckoutPreviewResponse } from '../api/types'
import {
  addInstanceLine,
  addStackLine,
  buildBuyNowLinesRequest,
  buildBuyNowRequest,
  buildCheckoutRequest,
  cartEstimatedTotalCents,
  cartTotalUnits,
  checkoutLinesSignature,
  clampCartQty,
  matchCartLinesToPreview,
  normalizeStoredCart,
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

  it('builds multi-line buy-now requests with exact ids and summed expected total', () => {
    expect(
      buildBuyNowLinesRequest(
        [
          { sku: 'skin-ak', instanceId: 'inst_a', qty: 1, unitPriceCents: 150 },
          { sku: 'skin-ak', instanceId: 'inst_b', qty: 1, unitPriceCents: 200 },
          { sku: 'skin-ak', instanceId: 'inst_c', qty: 1, unitPriceCents: 250 },
        ],
        { acceptChanged: true, expectedTotalCents: 610 },
      ),
    ).toEqual({
      items: [
        { instance_id: 'inst_a', qty: 1, expected_unit_price_cents: 150 },
        { instance_id: 'inst_b', qty: 1, expected_unit_price_cents: 200 },
        { instance_id: 'inst_c', qty: 1, expected_unit_price_cents: 250 },
      ],
      expected_total_cents: 610,
      accept_changed: true,
    })
    expect(
      buildBuyNowLinesRequest([{ sku: 'sticker-34_stack', qty: 3, unitPriceCents: 37 }]),
    ).toEqual({
      items: [{ sku: 'sticker-34_stack', qty: 3, expected_unit_price_cents: 37 }],
      expected_total_cents: 111,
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


describe('preview freshness and stable line matching', () => {
  it('changes the cart signature when lines, qty or expected price change', () => {
    const lines = [stackLine({ qty: 2 }), instanceLine()]
    const base = checkoutLinesSignature(lines)
    expect(checkoutLinesSignature([stackLine({ qty: 2 }), instanceLine()])).toBe(base)
    expect(checkoutLinesSignature([stackLine({ qty: 3 }), instanceLine()])).not.toBe(base)
    expect(checkoutLinesSignature([stackLine({ qty: 2 }), instanceLine({ unitPriceCents: 2_600 })])).not.toBe(base)
    expect(checkoutLinesSignature([stackLine({ qty: 2 })])).not.toBe(base)
  })

  it('maps preview lines and conflicts by stable key after earlier lines are removed', () => {
    const lineA = stackLine({ id: 'line_a', sku: 'sticker-a_stack', qty: 2, unitPriceCents: 10 })
    const lineB = instanceLine({ id: 'line_b', instanceId: 'inst_b', unitPriceCents: 2_500 })
    const previewFixture = preview({
      lines: [
        {
          index: 0,
          kind: 'stack',
          instance_id: null,
          sku: 'sticker-a_stack',
          qty: 2,
          unit_price_cents: 12,
          promo_id: null,
          promo_discount_bps: null,
          available: 10,
          valid: true,
          line_total_cents: 24,
          reason: null,
        },
        {
          index: 1,
          kind: 'instance',
          instance_id: 'inst_b',
          sku: 'skin-ak-redline_ft_normal',
          qty: 1,
          unit_price_cents: 2_600,
          promo_id: null,
          promo_discount_bps: null,
          available: 1,
          valid: true,
          line_total_cents: 2_600,
          reason: null,
        },
      ],
      changed_lines: [
        {
          index: 0,
          sku: 'sticker-a_stack',
          instance_id: null,
          expected_unit_price_cents: 10,
          current_unit_price_cents: 12,
          available: 10,
          reason: 'price_changed',
          message: 'Sticker A price changed',
        },
        {
          index: 1,
          sku: 'skin-ak-redline_ft_normal',
          instance_id: 'inst_b',
          expected_unit_price_cents: 2_500,
          current_unit_price_cents: 2_600,
          available: 1,
          reason: 'price_changed',
          message: 'AK price changed',
        },
      ],
    })
    // Only line B remains: it must receive B's quote and conflict, never A's index-0 data.
    const matches = matchCartLinesToPreview([lineB], previewFixture)
    expect(matches.get('line_b')?.line?.unit_price_cents).toBe(2_600)
    expect(matches.get('line_b')?.change?.message).toBe('AK price changed')
    expect(matches.has('line_a')).toBe(false)
    expect(matchCartLinesToPreview([lineA, lineB], null).get('line_b')?.line).toBeUndefined()
  })

  it('supports bulk quantity cart lines, stored-cart normalization and requests', () => {
    const bulk = addStackLine([], {
      sku: 'knife-vanilla_fn_normal',
      kind: 'bulk',
      name: '★ Knife',
      image: 'knife.png',
      rarityColor: '#eb4b4b',
      variantLine: 'Bulk',
      unitPriceCents: 10_000,
      stockLimit: 5,
      promoId: 'promo_1',
      qty: 3,
    })
    expect(bulk).toHaveLength(1)
    expect(bulk[0]).toMatchObject({
      kind: 'bulk',
      instanceId: null,
      qty: 3,
      stockLimit: 5,
      promoId: 'promo_1',
    })
    const merged = addStackLine(bulk, {
      sku: 'knife-vanilla_fn_normal',
      kind: 'bulk',
      name: '★ Knife',
      image: 'knife.png',
      rarityColor: '#eb4b4b',
      unitPriceCents: 10_000,
      stockLimit: 5,
      qty: 4,
    })
    expect(merged).toHaveLength(1)
    expect(merged[0].qty).toBe(5)

    expect(buildCheckoutRequest(bulk)).toEqual({
      items: [
        {
          sku: 'knife-vanilla_fn_normal',
          qty: 3,
          expected_unit_price_cents: 10_000,
        },
      ],
      expected_total_cents: 30_000,
      accept_changed: false,
    })

    const stored = normalizeStoredCart([
      ...bulk,
      { ...stackLine({ id: 'vc_legacy' }) },
      { id: 'bad', kind: 'unknown', sku: 'x', name: 'X', unitPriceCents: 1 },
      null,
    ])
    expect(stored.map((line) => line.kind)).toEqual(['bulk', 'stack'])
    expect(stored[0]).toMatchObject({ qty: 3, stockLimit: 5 })

    const previewFixture = preview({
      lines: [
        {
          index: 0,
          kind: 'bulk',
          instance_id: null,
          sku: 'knife-vanilla_fn_normal',
          qty: 3,
          unit_price_cents: 10_500,
          promo_id: null,
          promo_discount_bps: null,
          available: 4,
          valid: true,
          line_total_cents: 31_500,
          reason: null,
        },
      ],
      changed_lines: [
        {
          index: 0,
          sku: 'knife-vanilla_fn_normal',
          instance_id: null,
          expected_unit_price_cents: 10_000,
          current_unit_price_cents: 10_500,
          available: 4,
          reason: 'price_changed',
          message: 'Knife price changed',
        },
      ],
    })
    // A legacy stored `stack` line for the same SKU still matches the bulk preview.
    const matches = matchCartLinesToPreview(
      [bulk[0], { ...bulk[0], id: 'legacy', kind: 'stack', qty: 3 }],
      previewFixture,
    )
    expect(matches.get(bulk[0].id)?.line?.unit_price_cents).toBe(10_500)
    expect(matches.get(bulk[0].id)?.change?.message).toBe('Knife price changed')
    expect(matches.get('legacy')?.line?.kind).toBe('bulk')
  })
})
