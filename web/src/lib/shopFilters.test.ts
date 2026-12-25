import { describe, expect, it } from 'vitest'

import {
  activeShopChips,
  activeShopFilterCount,
  DEFAULT_SHOP_FILTERS,
  parseShopFilters,
  shopFiltersToApiParams,
  writeShopFiltersToParams,
} from './shopFilters'

describe('shopFilters', () => {
  it('parses defaults and aliases from URL params', () => {
    expect(parseShopFilters('')).toEqual(DEFAULT_SHOP_FILTERS)
    const parsed = parseShopFilters(
      'partner=shop&tab=trade&q=ak&categories=rifles,knives&rarity=rarity_rare&collection=collection-set-dust&wear=FN&edition=StatTrak&only_sale=1&in_stock=true&min_price_cents=100&max_price_cents=5000&min_discount_bps=1500&sort=price_asc&page=2&per_page=48',
    )
    expect(parsed).toMatchObject({
      search: 'ak',
      categories: 'rifles,knives',
      rarity: 'rarity_rare',
      collection: 'collection-set-dust',
      wear: 'fn',
      edition: 'stattrak',
      onlyPromo: true,
      inStock: true,
      priceMinCents: '100',
      priceMaxCents: '5000',
      minDiscountBps: '1500',
      sort: 'price_asc',
      page: 2,
      perPage: 48,
    })
    expect(parseShopFilters('sort=nope&page=0&per_page=999')).toMatchObject({
      sort: 'name_asc',
      page: 1,
      perPage: 60,
    })
  })

  it('writes shop filters while preserving partner/tab and unrelated params', () => {
    const params = writeShopFiltersToParams(
      new URLSearchParams('tab=trade&partner=shop&keep=1&only_sale=1&q=old'),
      {
        ...DEFAULT_SHOP_FILTERS,
        search: 'banana',
        categories: 'stickers',
        wear: 'fn',
        edition: 'normal',
        priceMaxCents: '500',
        minDiscountBps: '1000',
        onlyPromo: true,
        inStock: true,
        sort: 'discount_desc',
        page: 3,
        perPage: 48,
      },
    )
    expect(params.get('tab')).toBe('trade')
    expect(params.get('partner')).toBe('shop')
    expect(params.get('keep')).toBe('1')
    expect(params.get('search')).toBe('banana')
    expect(params.get('categories')).toBe('stickers')
    expect(params.get('wear')).toBe('fn')
    expect(params.get('edition')).toBe('normal')
    expect(params.get('max_price_cents')).toBe('500')
    expect(params.get('min_discount_bps')).toBe('1000')
    expect(params.get('only_promo')).toBe('1')
    expect(params.get('in_stock')).toBe('1')
    expect(params.get('sort')).toBe('discount_desc')
    expect(params.get('page')).toBe('3')
    expect(params.get('per_page')).toBe('48')
    expect(params.has('only_sale')).toBe(false)
    expect(params.has('q')).toBe(false)
  })

  it('maps filter state to exact shop API params', () => {
    expect(shopFiltersToApiParams(DEFAULT_SHOP_FILTERS)).toEqual({
      sort: 'name_asc',
      page: 1,
      per_page: 24,
    })
    expect(
      shopFiltersToApiParams({
        ...DEFAULT_SHOP_FILTERS,
        search: ' ak ',
        category: 'rifles',
        rarity: 'rarity_rare',
        collection: 'collection-set-dust',
        wear: 'ft',
        edition: 'souvenir',
        priceMinCents: '100',
        priceMaxCents: '5000',
        minDiscountBps: '1500',
        onlyPromo: true,
        inStock: true,
        sort: 'price_desc',
        page: 2,
        perPage: 48,
      }),
    ).toEqual({
      search: 'ak',
      categories: 'rifles',
      rarity: 'rarity_rare',
      collection: 'collection-set-dust',
      wear: 'ft',
      edition: 'souvenir',
      min_price_cents: 100,
      max_price_cents: 5000,
      min_discount_bps: 1500,
      only_promo: true,
      in_stock: true,
      sort: 'price_desc',
      page: 2,
      per_page: 48,
    })
  })

  it('counts active filters and builds chips with clear patches', () => {
    const filters = {
      ...DEFAULT_SHOP_FILTERS,
      search: 'banana',
      categories: 'stickers,rifles',
      wear: 'fn',
      priceMaxCents: '500',
      minDiscountBps: '1000',
      onlyPromo: true,
      inStock: true,
    }
    expect(activeShopFilterCount(filters)).toBe(7)
    const chips = activeShopChips(filters)
    expect(chips.map((chip) => chip.key)).toEqual([
      'search',
      'categories',
      'wear',
      'price_max',
      'discount',
      'only_promo',
      'in_stock',
    ])
    expect(chips.find((chip) => chip.key === 'categories')?.clear).toEqual({
      categories: '',
      category: '',
    })
    expect(chips.find((chip) => chip.key === 'only_promo')?.label).toBe('On sale only')
  })
})
