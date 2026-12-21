import { describe, expect, it } from 'vitest'

import {
  activeTradeFilterCount,
  DEFAULT_TRADE_FILTERS,
  parseTradeFilters,
  tradeFiltersToApiParams,
  writeTradeFiltersToParams,
} from './tradeFilters'

describe('tradeFilters', () => {
  it('parses URL params and keeps below-steam / lock / float / sort values', () => {
    const filters = parseTradeFilters(
      '?partner=contact_mara_voss&category=knives&only_below_steam=1&lock=instant&sort=below_steam&wear=fn,mw&min_price_cents=100&min_discount_bps=500&float_max_micro=150000&min_stickers=2&page=2&per_page=48',
    )
    expect(filters.category).toBe('knives')
    expect(filters.onlyBelowSteam).toBe(true)
    expect(filters.lock).toBe('instant')
    expect(filters.sort).toBe('below_steam')
    expect(filters.wear).toBe('fn,mw')
    expect(filters.priceMinCents).toBe('100')
    expect(filters.minDiscountBps).toBe('500')
    expect(filters.floatMaxMicro).toBe('150000')
    expect(filters.minStickers).toBe('2')
    expect(filters.page).toBe(2)
    expect(filters.perPage).toBe(48)
    expect(activeTradeFilterCount(filters)).toBeGreaterThan(5)
  })

  it('serializes filters to API params including below steam and preserves partner in URL', () => {
    const filters = {
      ...DEFAULT_TRADE_FILTERS,
      onlyBelowSteam: true,
      sort: 'below_steam' as const,
      priceMaxCents: '500',
      categories: 'knives,gloves',
      hasStickers: true,
      minStickers: '1',
      minDiscountBps: '500',
    }
    const params = tradeFiltersToApiParams(filters, 'trade_desk')
    expect(params).toMatchObject({
      partner: 'trade_desk',
      only_below_steam: true,
      sort: 'below_steam',
      max_price_cents: 500,
      min_discount_bps: 500,
      categories: 'knives,gloves',
      has_stickers: true,
      min_stickers: 1,
    })
    const search = writeTradeFiltersToParams(
      new URLSearchParams('partner=contact_mara_voss&foo=1'),
      filters,
    )
    expect(search.get('partner')).toBe('contact_mara_voss')
    expect(search.get('foo')).toBe('1')
    expect(search.get('only_below_steam')).toBe('1')
    expect(search.get('sort')).toBe('below_steam')
    expect(search.get('max_price_cents')).toBe('500')
    expect(search.get('min_discount_bps')).toBe('500')
    expect(search.get('categories')).toBe('knives,gloves')
  })

  it('falls back on unknown sort and clamps per_page', () => {
    const filters = parseTradeFilters('?sort=nope&per_page=999')
    expect(filters.sort).toBe('default')
    expect(filters.perPage).toBe(60)
  })
})
