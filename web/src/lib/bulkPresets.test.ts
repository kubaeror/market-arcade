import { describe, expect, it } from 'vitest'

import {
  BASKET_TEMPLATES_MAX,
  BULK_PRESET_PRICE_OFFSET_BPS_MAX,
  BULK_PRESET_PRICE_OFFSET_BPS_MIN,
  BULK_PRESETS_MAX,
  PROFILE_PREFERENCES_SCHEMA_VERSION,
  applyPriceOffsetCents,
  defaultProfilePreferences,
  filterBySkuFilters,
  parseFilterTerms,
  parseProfilePreferencesState,
  parseQtyCap,
  sortBulkGroups,
  validateBulkPreset,
  validateProfilePreferences,
  type BasketTemplate,
  type BulkPreset,
  type ProfilePreferences,
} from './bulkPresets'

function preset(overrides: Partial<BulkPreset> = {}): BulkPreset {
  return {
    id: 'preset_1',
    name: 'Quick cases',
    kind: 'listing',
    price_offset_bps: 0,
    sku_filters: [],
    group_qty_cap: 10,
    sort_by: 'value',
    sort_dir: 'desc',
    ...overrides,
  }
}

function template(overrides: Partial<BasketTemplate> = {}): BasketTemplate {
  return {
    id: 'template_1',
    name: 'Morning list',
    legs: [{ sku: 'crate-4669_stack', qty: 2, price_cents: 150 }],
    ...overrides,
  }
}

function preferences(overrides: Partial<ProfilePreferences> = {}): ProfilePreferences {
  return {
    schema_version: PROFILE_PREFERENCES_SCHEMA_VERSION,
    bulk_presets: [preset()],
    basket_templates: [template()],
    ...overrides,
  }
}

describe('bulkPresets schema validation', () => {
  it('round-trips valid preferences over JSON with canonical trimming', () => {
    const input = preferences({
      bulk_presets: [
        preset({
          id: '  preset_1  ',
          name: '  Quick cases  ',
          sku_filters: [' crate-4669_stack ', 'crate-4669_stack'],
          price_offset_bps: -250,
        }),
      ],
    })
    const result = validateProfilePreferences(JSON.parse(JSON.stringify(input)))
    expect(result.ok).toBe(true)
    if (!result.ok) return
    expect(result.preferences.bulk_presets[0]?.name).toBe('Quick cases')
    expect(result.preferences.bulk_presets[0]?.sku_filters).toEqual(['crate-4669_stack'])
    expect(result.preferences.bulk_presets[0]?.price_offset_bps).toBe(-250)
    expect(result.preferences.basket_templates[0]?.legs[0]?.price_cents).toBe(150)
  })

  it('rejects malformed documents and returns a clean disabled default state', () => {
    for (const malformed of [
      null,
      {},
      { schema_version: 2, bulk_presets: [], basket_templates: [] },
      { schema_version: 1, bulk_presets: 'not-an-array', basket_templates: [] },
      preferences({ bulk_presets: [{ ...preset(), kind: 'unknown' } as unknown as BulkPreset] }),
      preferences({ bulk_presets: [preset({ price_offset_bps: BULK_PRESET_PRICE_OFFSET_BPS_MAX + 1 })] }),
      preferences({ bulk_presets: [preset({ price_offset_bps: BULK_PRESET_PRICE_OFFSET_BPS_MIN - 1 })] }),
      preferences({ bulk_presets: [preset(), preset()] }),
      preferences({ bulk_presets: Array.from({ length: BULK_PRESETS_MAX + 1 }, (_, i) => preset({ id: `p_${i}`, name: `P ${i}` })) }),
      preferences({ basket_templates: Array.from({ length: BASKET_TEMPLATES_MAX + 1 }, (_, i) => template({ id: `t_${i}`, name: `T ${i}` })) }),
      preferences({ basket_templates: [template({ legs: [] })] }),
      preferences({ basket_templates: [template({ legs: [{ sku: 'crate-4669_stack', qty: 1, price_cents: 0 }] })] }),
      preferences({ basket_templates: [template({ legs: [{ sku: 'crate-4669_stack', qty: 1, price_cents: 1_000_000_001 }] })] }),
    ]) {
      const validated = validateProfilePreferences(malformed)
      expect(validated.ok).toBe(false)
      const state = parseProfilePreferencesState(malformed)
      expect(state.usable).toBe(false)
      expect(state.error).toBeTruthy()
      expect(state.preferences).toEqual(defaultProfilePreferences())
    }
  })

  it('rejects a template leg price above the shared MAX_PRICE_CENTS cap', () => {
    const overCap = preferences({
      basket_templates: [
        template({
          legs: [{ sku: 'crate-4669_stack', qty: 1, price_cents: 1_000_000_001 }],
        }),
      ],
    })
    const result = validateProfilePreferences(overCap)
    expect(result.ok).toBe(false)
    if (result.ok) return
    expect(result.error).toMatch(/price/i)
  })

  it('validates one preset with caps, unique SKU filters and safe ids', () => {
    expect(validateBulkPreset(preset()).ok).toBe(true)
    expect(validateBulkPreset(preset({ id: 'bad id!' })).ok).toBe(false)
    expect(validateBulkPreset(preset({ name: '   ' })).ok).toBe(false)
    expect(validateBulkPreset(preset({ group_qty_cap: 0 })).ok).toBe(false)
    expect(validateBulkPreset(preset({ group_qty_cap: 10_001 })).ok).toBe(false)
    expect(validateBulkPreset(preset({ sort_by: 'volume' as never })).ok).toBe(false)
    expect(validateBulkPreset(preset({ sort_dir: 'up' as never })).ok).toBe(false)
    expect(
      validateBulkPreset(preset({ sku_filters: Array.from({ length: 21 }, (_, i) => `sku-${i}`) })).ok,
    ).toBe(false)
    expect(
      validateBulkPreset(preset({ sku_filters: ['a', 'a'] })).ok,
    ).toBe(false)
    const parsed = parseProfilePreferencesState(preferences())
    expect(parsed.usable).toBe(true)
    expect(parsed.preferences.bulk_presets).toHaveLength(1)
  })
})

describe('bulkPresets application helpers', () => {
  it('applies deterministic price offsets in integer cents and never returns non-positive prices', () => {
    expect(applyPriceOffsetCents(10_000, 0)).toBe(10_000)
    expect(applyPriceOffsetCents(10_000, 250)).toBe(10_250)
    expect(applyPriceOffsetCents(10_000, -250)).toBe(9_750)
    expect(applyPriceOffsetCents(101, 100)).toBe(102)
    expect(applyPriceOffsetCents(1, -5_000)).toBeNull()
    expect(applyPriceOffsetCents(10_000, 5_001)).toBeNull()
  })

  it('filters by SKU substring case-insensitively and sorts deterministically with sku tie-break', () => {
    const groups = [
      { sku: 'crate-b_stack', name: 'Case B', valueCents: 1_000, floatMicro: null, rarity: 'rarity_common_weapon', liquidity: 'low' },
      { sku: 'skin-a_ft_normal', name: 'Skin A', valueCents: 1_000, floatMicro: 200_000, rarity: 'rarity_mythical_weapon', liquidity: 'high' },
      { sku: 'skin-b_ft_normal', name: 'Skin B', valueCents: 3_000, floatMicro: 100_000, rarity: 'rarity_ancient_weapon', liquidity: 'medium' },
    ]
    const metrics = (group: (typeof groups)[number]) => ({
      valueCents: group.valueCents,
      floatMicro: group.floatMicro,
      rarityRank: group.rarity,
      liquidityRank: group.liquidity,
    })
    expect(filterBySkuFilters(groups, []).map((g) => g.sku)).toEqual(groups.map((g) => g.sku))
    expect(filterBySkuFilters(groups, ['SKIN-']).map((g) => g.sku)).toEqual([
      'skin-a_ft_normal',
      'skin-b_ft_normal',
    ])
    expect(filterBySkuFilters(groups, ['case b']).map((g) => g.sku)).toEqual(['crate-b_stack'])

    const valueDesc = sortBulkGroups(groups, 'value', 'desc', metrics).map((g) => g.sku)
    expect(valueDesc).toEqual(['skin-b_ft_normal', 'crate-b_stack', 'skin-a_ft_normal'])
    const valueAsc = sortBulkGroups(groups, 'value', 'asc', metrics).map((g) => g.sku)
    expect(valueAsc).toEqual(['crate-b_stack', 'skin-a_ft_normal', 'skin-b_ft_normal'])
    const floatAsc = sortBulkGroups(groups, 'float', 'asc', metrics).map((g) => g.sku)
    expect(floatAsc).toEqual(['skin-b_ft_normal', 'skin-a_ft_normal', 'crate-b_stack'])
    const floatDesc = sortBulkGroups(groups, 'float', 'desc', metrics).map((g) => g.sku)
    expect(floatDesc).toEqual(['skin-a_ft_normal', 'skin-b_ft_normal', 'crate-b_stack'])
    const rarityDesc = sortBulkGroups(groups, 'rarity', 'desc', metrics).map((g) => g.sku)
    expect(rarityDesc).toEqual(['skin-b_ft_normal', 'skin-a_ft_normal', 'crate-b_stack'])
    const liquidityDesc = sortBulkGroups(groups, 'liquidity', 'desc', metrics).map((g) => g.sku)
    expect(liquidityDesc).toEqual(['skin-a_ft_normal', 'skin-b_ft_normal', 'crate-b_stack'])
  })
})

describe('bulk preset input parsing', () => {
  it('splits SKU filter terms on commas and newlines and drops blanks', () => {
    expect(parseFilterTerms('case-1, awp\n  case-2 ,, \n')).toEqual([
      'case-1',
      'awp',
      'case-2',
    ])
    expect(parseFilterTerms('  , \n ')).toEqual([])
  })

  it('parses only whole-number group quantity caps between 1 and 10,000', () => {
    expect(parseQtyCap(' 5 ')).toBe(5)
    expect(parseQtyCap('10000')).toBe(10_000)
    expect(parseQtyCap('0')).toBeNull()
    expect(parseQtyCap('10001')).toBeNull()
    expect(parseQtyCap('1.5')).toBeNull()
    expect(parseQtyCap('')).toBeNull()
    expect(parseQtyCap('-2')).toBeNull()
  })
})
