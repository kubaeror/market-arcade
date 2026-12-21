import { describe, expect, it } from 'vitest'

import {
  activeVaultFilterCount,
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
  })

  it('falls back to defaults for unknown sort/intake and round-trips cleanly', () => {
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
