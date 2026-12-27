import { describe, expect, it } from 'vitest'

import {
  EMPTY_AUTO_BUY_FORM,
  buildAutoBuyRequest,
  ruleToAutoBuyForm,
} from './autoBuy'
import type { AutoBuyRule } from '../api/types'

const NOW = 1_766_000_000_000

function validForm() {
  return {
    ...EMPTY_AUTO_BUY_FORM,
    label: 'Ruby sniper',
    selectorMode: 'sku' as const,
    sku: 'skin-x_fn_normal',
    targetLabel: 'AK-47 | Test',
    maxUnitPriceDollars: '125.50',
    budgetDollars: '500.00',
    maxQtyPerFill: '1',
    totalQty: '2',
    cooldownMinutes: '15',
    expiresHours: '24',
    wear: 'fn',
    edition: 'normal',
    patternTier: 'ruby',
    floatMax: '0.01',
    floatPercentilePercent: '1',
    minStickers: '1',
    maxStickers: '2',
    requiredStickerSku: 'sticker-34_stack',
    minDiscountPercent: '5',
    certifiedOnly: true,
  }
}

describe('autoBuy form helpers', () => {
  it('builds a validated request with integer cents/bps/micros and expiry', () => {
    const { request, error } = buildAutoBuyRequest(validForm(), NOW)
    expect(error).toBeUndefined()
    expect(request).toMatchObject({
      label: 'Ruby sniper',
      enabled: true,
      sku: 'skin-x_fn_normal',
      base_id: null,
      max_unit_price_cents: 12_550,
      budget_cents: 50_000,
      total_qty: 2,
      max_qty_per_fill: 1,
      cooldown_ms: 900_000,
      expires_at_ms: NOW + 24 * 3_600_000,
      wear: 'fn',
      edition: 'normal',
      pattern_tier: 'ruby',
      float_max_micro: 10_000,
      float_percentile_max_bps: 100,
      min_stickers: 1,
      max_stickers: 2,
      min_discount_bps: 500,
      certified_only: true,
    })
  })

  it('supports base-item targets and rejects invalid bounds', () => {
    const base = {
      ...validForm(),
      selectorMode: 'base' as const,
      sku: '',
      baseId: 'skin-x',
    }
    const built = buildAutoBuyRequest(base, NOW)
    expect(built.request?.base_id).toBe('skin-x')
    expect(built.request?.sku).toBeNull()

    expect(buildAutoBuyRequest({ ...validForm(), label: '   ' }, NOW).error).toMatch(/label/i)
    expect(buildAutoBuyRequest({ ...validForm(), sku: '' }, NOW).error).toMatch(/SKU|base/i)
    expect(buildAutoBuyRequest({ ...validForm(), maxUnitPriceDollars: '0' }, NOW).error).toMatch(
      /price/i,
    )
    expect(buildAutoBuyRequest({ ...validForm(), budgetDollars: '' }, NOW).error).toMatch(
      /budget/i,
    )
    expect(
      buildAutoBuyRequest({ ...validForm(), totalQty: '1', maxQtyPerFill: '2' }, NOW).error,
    ).toMatch(/per fill/i)
    expect(
      buildAutoBuyRequest({ ...validForm(), floatMin: '0.5', floatMax: '0.1' }, NOW).error,
    ).toMatch(/float/i)
    expect(
      buildAutoBuyRequest({ ...validForm(), minStickers: '3', maxStickers: '2' }, NOW).error,
    ).toMatch(/stickers/i)
    expect(buildAutoBuyRequest({ ...validForm(), minStickers: '6' }, NOW).error).toMatch(
      /cannot exceed 5/i,
    )
    expect(buildAutoBuyRequest({ ...validForm(), maxStickers: '6' }, NOW).error).toMatch(
      /cannot exceed 5/i,
    )
    expect(
      buildAutoBuyRequest({ ...validForm(), maxStickers: '5', requiredStickerSlot: '4' }, NOW).error,
    ).toBeUndefined()
    expect(
      buildAutoBuyRequest({ ...validForm(), requiredStickerSlot: '5' }, NOW).error,
    ).toMatch(/slot/i)
    expect(
      buildAutoBuyRequest({ ...validForm(), minDiscountPercent: '95' }, NOW).error,
    ).toMatch(/discount/i)
    expect(
      buildAutoBuyRequest({ ...validForm(), expiresHours: '721' }, NOW).error,
    ).toMatch(/expiry/i)
  })

  it('converts stored rules back into editable form state', () => {
    const rule: AutoBuyRule = {
      id: 'abr_000001',
      label: 'Sticker dips',
      enabled: false,
      sku: null,
      base_id: 'skin-x',
      wear: null,
      edition: null,
      float_min_micro: null,
      float_max_micro: 20_000,
      float_percentile_max_bps: 250,
      pattern_tier: 'fade',
      phase: 'Phase 2',
      min_stickers: null,
      max_stickers: null,
      required_sticker_sku: null,
      required_sticker_slot: null,
      certified_only: false,
      featured_only: false,
      crafted_only: true,
      max_unit_price_cents: 4_250,
      min_discount_bps: 750,
      max_qty_per_fill: 2,
      total_qty: 5,
      budget_cents: 12_300,
      spent_cents: 1_000,
      filled_qty: 2,
      cooldown_ms: 600_000,
      expires_at_ms: NOW + 2 * 3_600_000,
      created_at_ms: NOW - 1_000,
      updated_at_ms: NOW,
      last_trigger_at_ms: NOW - 10_000,
      trigger_count: 2,
      triggers: [],
      status: 'paused',
      remaining_budget_cents: 11_300,
      remaining_qty: 3,
      target_name: 'AK-47 | Test',
    }
    const form = ruleToAutoBuyForm(rule, NOW)
    expect(form).toMatchObject({
      label: 'Sticker dips',
      enabled: false,
      selectorMode: 'base',
      baseId: 'skin-x',
      targetLabel: 'AK-47 | Test',
      floatMax: '0.02',
      floatPercentilePercent: '2.5',
      patternTier: 'fade',
      phase: 'Phase 2',
      craftedOnly: true,
      maxUnitPriceDollars: '42.50',
      minDiscountPercent: '7.5',
      maxQtyPerFill: '2',
      totalQty: '5',
      budgetDollars: '123.00',
      cooldownMinutes: '10',
      expiresHours: '2',
    })
  })
})
