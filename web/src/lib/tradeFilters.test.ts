import { describe, expect, it } from 'vitest'

import {
  activeTradeFilterCount,
  addRecentTradeSearch,
  DEFAULT_SAVED_TRADE_FILTERS,
  DEFAULT_TRADE_FILTERS,
  parseTradeFilters,
  readRecentTradeSearches,
  recentTradeSearchesKey,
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


describe('Trade+ filters', () => {
  it('parses and serializes ending-soon, lock modes and favorites filters', () => {
    const filters = parseTradeFilters(
      '?lock=ending_soon&ending_within_ms=21600000&favorites_only=1&sort=ending_soon',
    )
    expect(filters.lock).toBe('ending_soon')
    expect(filters.endingWithinMs).toBe('21600000')
    expect(filters.favoritesOnly).toBe(true)
    expect(filters.sort).toBe('ending_soon')
    const params = tradeFiltersToApiParams(filters, 'bot_collector')
    expect(params).toMatchObject({
      partner: 'bot_collector',
      lock: 'ending_soon',
      ending_within_ms: 21600000,
      favorites_only: true,
      sort: 'ending_soon',
    })
    const search = writeTradeFiltersToParams(new URLSearchParams(), filters)
    expect(search.get('lock')).toBe('ending_soon')
    expect(search.get('ending_within_ms')).toBe('21600000')
    expect(search.get('favorites_only')).toBe('1')
    expect(parseTradeFilters('?lock=locked').lock).toBe('locked')
    expect(parseTradeFilters('?lock=instant').lock).toBe('instant')
    expect(parseTradeFilters('?ending_within_ms=abc').endingWithinMs).toBe('')
    // A stale ending window never narrows non-ending-soon modes.
    expect(parseTradeFilters('?lock=instant&ending_within_ms=21600000').endingWithinMs).toBe('')
    const stale = { ...filters, lock: 'instant' as const }
    expect(tradeFiltersToApiParams(stale, 'trade_desk').ending_within_ms).toBeUndefined()
    expect(writeTradeFiltersToParams(new URLSearchParams(), stale).has('ending_within_ms')).toBe(false)
  })

  it('includes the Float < 0.10 preset', () => {
    const preset = DEFAULT_SAVED_TRADE_FILTERS.find((entry) => entry.name === 'Float < 0.10')
    expect(preset).toBeDefined()
    expect(preset?.filters.floatMaxMicro).toBe('100000')
    expect(preset?.preset).toBe(true)
    expect(DEFAULT_SAVED_TRADE_FILTERS.map((entry) => entry.name)).toEqual(
      expect.arrayContaining(['Under $5', 'Knives', 'Below Steam', 'Float < 0.10']),
    )
  })

  it('stores recent searches per profile (deduped, newest first, capped)', () => {
    window.localStorage.clear()
    expect(readRecentTradeSearches('p_1')).toEqual([])
    addRecentTradeSearch('p_1', 'banana')
    addRecentTradeSearch('p_1', 'knife')
    addRecentTradeSearch('p_1', 'BANANA')
    expect(readRecentTradeSearches('p_1')).toEqual(['BANANA', 'knife'])
    expect(readRecentTradeSearches('p_2')).toEqual([])
    for (let index = 0; index < 12; index += 1) {
      addRecentTradeSearch('p_1', `term-${index}`)
    }
    const stored = readRecentTradeSearches('p_1')
    expect(stored).toHaveLength(8)
    expect(stored[0]).toBe('term-11')
    expect(window.localStorage.getItem(recentTradeSearchesKey('p_1'))).toContain('term-11')
  })
})
