import { describe, expect, it } from 'vitest'

import {
  activeVaultFilterCount,
  applyCampaignFilter,
  clearCampaignFilter,
  DEFAULT_VAULT_FILTERS,
  parseVaultFilters,
  vaultFiltersToApiParams,
  vaultFiltersToSearch,
} from './vaultFilters'

describe('vault filters URL sync', () => {
  it('parses shared Market-style filters and Vault extras from the URL', () => {
    const filters = parseVaultFilters(
      'category=rifles&rarity=rarity_mythical_weapon&wear=ft&edition=normal&price_min_cents=100&price_max_cents=5000&min_discount_bps=2000&only_sale=1&in_stock=true&intake_state=limited&sort=price_asc&page=2&view=list',
    )
    expect(filters.category).toBe('rifles')
    expect(filters.rarity).toBe('rarity_mythical_weapon')
    expect(filters.wear).toBe('ft')
    expect(filters.edition).toBe('normal')
    expect(filters.priceMinCents).toBe('100')
    expect(filters.priceMaxCents).toBe('5000')
    expect(filters.minDiscountBps).toBe('2000')
    expect(filters.onlySale).toBe(true)
    expect(filters.inStock).toBe(true)
    expect(filters.intakeState).toBe('limited')
    expect(filters.sort).toBe('price_asc')
    expect(filters.page).toBe(2)
    expect(filters.view).toBe('list')
    expect(activeVaultFilterCount(filters)).toBe(10)
    const below = parseVaultFilters('below_steam=1&sort=price_to_steam_asc')
    expect(below.belowSteam).toBe(true)
    expect(below.sort).toBe('price_to_steam_asc')
    expect(vaultFiltersToApiParams(below)).toMatchObject({
      below_steam: true,
      sort: 'price_to_steam_asc',
    })
    expect(vaultFiltersToSearch(below).get('below_steam')).toBe('1')
    expect(parseVaultFilters('only_promo=true').onlySale).toBe(true)
  })

  it('falls back to defaults for unknown sort/intake and round-trips cleanly', () => {
    expect(DEFAULT_VAULT_FILTERS.sort).toBe('price_to_steam_asc')
    const fallback = parseVaultFilters('sort=unknown&intake_state=weird&page=0')
    expect(fallback.sort).toBe(DEFAULT_VAULT_FILTERS.sort)
    expect(fallback.intakeState).toBe('')
    expect(fallback.page).toBe(1)

    const search = vaultFiltersToSearch({
      ...DEFAULT_VAULT_FILTERS,
      search: 'ak',
      category: 'rifles',
      onlySale: true,
      minDiscountBps: '1000',
      inStock: true,
      page: 3,
      view: 'list',
    })
    const roundTripped = parseVaultFilters(search)
    expect(roundTripped.search).toBe('ak')
    expect(roundTripped.category).toBe('rifles')
    expect(roundTripped.onlySale).toBe(true)
    expect(roundTripped.minDiscountBps).toBe('1000')
    expect(roundTripped.inStock).toBe(true)
    expect(roundTripped.page).toBe(3)
    expect(roundTripped.view).toBe('list')
  })

  it('maps Vault filter state to the API query params', () => {
    const api = vaultFiltersToApiParams({
      ...DEFAULT_VAULT_FILTERS,
      search: ' redline ',
      priceMinCents: '100',
      priceMaxCents: '5000',
      minDiscountBps: '1500',
      onlySale: true,
      inStock: true,
      intakeState: 'open',
      sort: 'discount',
    })
    expect(api).toMatchObject({
      sort: 'discount',
      search: 'redline',
      min_price_cents: 100,
      max_price_cents: 5000,
      min_discount_bps: 1500,
      only_sale: true,
      in_stock: true,
      intake_state: 'open',
      page: 1,
      per_page: 24,
    })
  })
})

describe('campaign CTA links on /vault', () => {
  it('translates promo_only into only_sale and keeps campaign id', () => {
    const parsed = parseVaultFilters('?campaign=camp_00000001&promo_only=true')
    expect(parsed.campaign).toBe('camp_00000001')
    expect(parsed.onlySale).toBe(true)
    const api = vaultFiltersToApiParams(parsed)
    expect(api.only_sale).toBe(true)
    const search = vaultFiltersToSearch(parsed)
    expect(search.get('campaign')).toBe('camp_00000001')
    expect(search.get('only_sale')).toBe('1')
  })

  it('applies campaign filter metadata on top of URL filters', () => {
    const base = parseVaultFilters('campaign=camp_00000001&promo_only=true')
    const effective = applyCampaignFilter(base, {
      categories: ['stickers'],
      category: 'stickers',
      collection: null,
      promo_only: true,
      max_price_cents: 500,
      sort: 'discount',
    })
    expect(effective.category).toBe('stickers')
    expect(effective.priceMaxCents).toBe('500')
    expect(effective.sort).toBe('discount')
    expect(effective.onlySale).toBe(true)
    const api = vaultFiltersToApiParams(effective)
    expect(api).toMatchObject({
      category: 'stickers',
      max_price_cents: 500,
      sort: 'discount',
      only_sale: true,
    })

    // Multi-category campaigns without a single primary category do not narrow
    // to just the first category.
    const multi = applyCampaignFilter(DEFAULT_VAULT_FILTERS, {
      categories: ['knives', 'gloves'],
      category: null,
      collection: null,
      promo_only: true,
      max_price_cents: null,
      sort: 'discount',
    })
    expect(multi.category).toBe('')
    expect(multi.onlySale).toBe(true)
  })

  it('keeps explicit user overrides when they differ from campaign defaults', () => {
    const base = parseVaultFilters(
      'campaign=camp_00000001&category=knives&sort=price_asc&only_sale=1',
    )
    const effective = applyCampaignFilter(base, {
      categories: ['stickers'],
      category: 'stickers',
      collection: null,
      promo_only: true,
      max_price_cents: 500,
      sort: 'discount',
    })
    expect(effective.category).toBe('knives')
    expect(effective.sort).toBe('price_asc')
    expect(effective.priceMaxCents).toBe('500')
  })
})

describe('campaign hydration marker and multi-category filters', () => {
  it('skips campaign re-application once the URL is marked as campaign-applied', () => {
    const hydrated = parseVaultFilters(
      'campaign=camp_1&promo_only=true&campaign_applied=1&only_sale=1&category=stickers',
    )
    expect(hydrated.campaignApplied).toBe(true)
    const cleared = { ...hydrated, category: '' }
    const result = applyCampaignFilter(cleared, {
      categories: ['stickers'],
      category: 'stickers',
      collection: null,
      promo_only: true,
      max_price_cents: 500,
      sort: 'discount',
    })
    expect(result.category).toBe('')
    expect(result.onlySale).toBe(true)
    const search = vaultFiltersToSearch(result)
    expect(search.get('campaign')).toBe('camp_1')
    expect(search.get('campaign_applied')).toBe('1')
    expect(search.has('category')).toBe(false)
  })

  it('maps multi-category campaign filters to categories= and round-trips the parameter', () => {
    const effective = applyCampaignFilter(DEFAULT_VAULT_FILTERS, {
      categories: ['knives', 'gloves'],
      category: null,
      collection: null,
      promo_only: true,
      max_price_cents: null,
      sort: 'discount',
    })
    expect(effective.category).toBe('')
    expect(effective.categories).toBe('knives,gloves')
    expect(effective.onlySale).toBe(true)
    expect(vaultFiltersToApiParams(effective)).toMatchObject({
      categories: 'knives,gloves',
      only_sale: true,
    })
    const search = vaultFiltersToSearch(effective)
    expect(search.get('categories')).toBe('knives,gloves')
    const reparsed = parseVaultFilters(search)
    expect(reparsed.categories).toBe('knives,gloves')
    expect(activeVaultFilterCount(reparsed)).toBe(2)
  })
})

describe('clearCampaignFilter', () => {
  it('removes campaign-derived values but keeps unrelated user filters and overrides', () => {
    const filter = {
      categories: ['stickers'],
      category: 'stickers',
      collection: null,
      promo_only: true,
      max_price_cents: 500,
      sort: 'discount',
    }
    const base = parseVaultFilters(
      'campaign=camp_1&campaign_applied=1&category=stickers&only_sale=1&price_max_cents=500&search=banana&rarity=rarity_common&wear=ft',
    )
    const cleared = clearCampaignFilter(base, filter)
    expect(cleared.campaign).toBe('')
    expect(cleared.campaignApplied).toBe(false)
    expect(cleared.category).toBe('')
    expect(cleared.onlySale).toBe(false)
    expect(cleared.priceMaxCents).toBe('')
    expect(cleared.sort).toBe(DEFAULT_VAULT_FILTERS.sort)
    expect(cleared.search).toBe('banana')
    expect(cleared.rarity).toBe('rarity_common')
    expect(cleared.wear).toBe('ft')

    const overridden = { ...base, category: 'rifles', sort: 'price_asc' as const }
    const clearedOverride = clearCampaignFilter(overridden, filter)
    expect(clearedOverride.category).toBe('rifles')
    expect(clearedOverride.sort).toBe('price_asc')
  })
})
