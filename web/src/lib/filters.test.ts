import { describe, expect, it } from 'vitest'

import {
  activeMarketFilterCount,
  DEFAULT_MARKET_FILTERS,
  filtersForSavedView,
  marketFiltersToApiParams,
  marketFiltersToSearch,
  parseMarketFilters,
} from './filters'

describe('market URL filter state', () => {
  it('parses an empty query into defaults', () => {
    expect(parseMarketFilters('')).toEqual(DEFAULT_MARKET_FILTERS)
    expect(parseMarketFilters('?sort=bogus&page=-3&view=weird')).toEqual(
      DEFAULT_MARKET_FILTERS,
    )
  })

  it('parses every supported filter and normalizes invalid values', () => {
    const parsed = parseMarketFilters(
      'search=AK-47&category=rifles&rarity=rarity_rare_weapon&collection=collection-set-dust' +
        '&wear=ft&edition=stattrak&price_min_cents=100&price_max_cents=abc&sort=biggest_discount' +
        '&page=3&view=list&only_discounted=1&only_with_orders=true&only_listed=1&per_page=48',
    )
    expect(parsed.search).toBe('AK-47')
    expect(parsed.category).toBe('rifles')
    expect(parsed.rarity).toBe('rarity_rare_weapon')
    expect(parsed.collection).toBe('collection-set-dust')
    expect(parsed.wear).toBe('ft')
    expect(parsed.edition).toBe('stattrak')
    expect(parsed.priceMinCents).toBe('100')
    expect(parsed.priceMaxCents).toBe('')
    expect(parsed.sort).toBe('biggest_discount')
    expect(parsed.page).toBe(3)
    expect(parsed.view).toBe('list')
    expect(parsed.onlyDiscounted).toBe(true)
    expect(parsed.onlyWithOrders).toBe(true)
    expect(parsed.onlyListed).toBe(true)
    expect(parsed.perPage).toBe(48)
  })

  it('round-trips non-default filters cleanly and omits defaults', () => {
    const filters = {
      ...DEFAULT_MARKET_FILTERS,
      search: 'Redline',
      category: 'rifles',
      sort: 'price_desc' as const,
      page: 2,
      view: 'list' as const,
      onlyDiscounted: true,
    }
    const query = marketFiltersToSearch(filters).toString()
    expect(query).toContain('search=Redline')
    expect(query).toContain('category=rifles')
    expect(query).toContain('sort=price_desc')
    expect(query).toContain('page=2')
    expect(query).toContain('view=list')
    expect(query).toContain('only_discounted=1')
    expect(parseMarketFilters(query)).toEqual(filters)

    const search = marketFiltersToSearch(DEFAULT_MARKET_FILTERS)
    expect(search.toString()).toBe('')
  })

  it('converts filters to API params', () => {
    const params = marketFiltersToApiParams({
      ...DEFAULT_MARKET_FILTERS,
      search: '  AWP ',
      category: 'rifles',
      priceMinCents: '500',
      priceMaxCents: '2500',
      sort: 'top_volume',
      page: 2,
      perPage: 48,
      onlyWithOrders: true,
    })
    expect(params).toEqual({
      search: 'AWP',
      category: 'rifles',
      price_min_cents: 500,
      price_max_cents: 2500,
      sort: 'top_volume',
      page: 2,
      per_page: 48,
      only_with_orders: true,
    })
  })

  it('counts active filters but ignores sort/page/view', () => {
    expect(activeMarketFilterCount(DEFAULT_MARKET_FILTERS)).toBe(0)
    expect(
      activeMarketFilterCount({
        ...DEFAULT_MARKET_FILTERS,
        sort: 'price_desc',
        page: 4,
        view: 'list',
      }),
    ).toBe(0)
    expect(
      activeMarketFilterCount({
        ...DEFAULT_MARKET_FILTERS,
        search: 'ak',
        wear: 'fn',
        onlyDiscounted: true,
      }),
    ).toBe(3)
  })

  it('resets page when preparing a saved view', () => {
    const saved = filtersForSavedView({ ...DEFAULT_MARKET_FILTERS, page: 4, category: 'knives' })
    expect(saved.page).toBe(1)
    expect(saved.category).toBe('knives')
  })
})

describe('market below-Steam filters and sorts', () => {
  it('parses/serializes only_listed/has_ask and maps below-Steam sort keys', () => {
    const parsed = parseMarketFilters('has_ask=1&sort=below_steam')
    expect(parsed.onlyListed).toBe(true)
    expect(parsed.sort).toBe('below_steam')
    expect(activeMarketFilterCount(parsed)).toBe(1)
    expect(marketFiltersToApiParams(parsed)).toMatchObject({
      only_listed: true,
      sort: 'below_steam',
    })
    expect(marketFiltersToSearch(parsed).get('only_listed')).toBe('1')
    const ratio = parseMarketFilters('sort=price_to_steam_asc')
    expect(ratio.sort).toBe('price_to_steam_asc')
    expect(marketFiltersToApiParams(ratio).sort).toBe('price_to_steam_asc')
  })
})

describe('market float range filters', () => {
  it('parses and serializes float_min_micro/float_max_micro with API params', () => {
    const parsed = parseMarketFilters('float_min_micro=150000&float_max_micro=400000')
    expect(parsed.floatMinMicro).toBe('150000')
    expect(parsed.floatMaxMicro).toBe('400000')
    expect(activeMarketFilterCount(parsed)).toBe(2)
    const api = marketFiltersToApiParams(parsed)
    expect(api.float_min_micro).toBe(150000)
    expect(api.float_max_micro).toBe(400000)
    const query = marketFiltersToSearch(parsed).toString()
    expect(query).toContain('float_min_micro=150000')
    expect(query).toContain('float_max_micro=400000')
  })
})


describe('market sticker taxonomy filters', () => {
  it('parses and serializes sticker taxonomy URL params and alias', () => {
    const parsed = parseMarketFilters(
      'sticker_type=team&sticker_effect=Gold&tournament=IEM-Rio-2022&team=00%20Nation',
    )
    expect(parsed.stickerType).toBe('team')
    expect(parsed.stickerEffect).toBe('gold')
    expect(parsed.tournament).toBe('iem_rio_2022')
    expect(parsed.team).toBe('00_nation')
    expect(activeMarketFilterCount(parsed)).toBe(4)
    const params = marketFiltersToApiParams(parsed)
    expect(params).toMatchObject({
      sticker_type: 'team',
      sticker_effect: 'gold',
      tournament: 'iem_rio_2022',
      team: '00_nation',
    })
    const search = marketFiltersToSearch(parsed)
    expect(search.get('sticker_type')).toBe('team')
    expect(search.get('sticker_effect')).toBe('gold')
    expect(search.get('tournament')).toBe('iem_rio_2022')
    expect(search.get('team')).toBe('00_nation')
    expect(search.get('effect')).toBeNull()
  })

  it('accepts the effect alias while serializing canonical sticker_effect', () => {
    const parsed = parseMarketFilters('sticker_effect=&effect=gold')
    expect(parsed.stickerEffect).toBe('gold')
    expect(marketFiltersToSearch(parsed).get('sticker_effect')).toBe('gold')
  })

  it('keeps empty sticker params out of URLs and API params', () => {
    const search = marketFiltersToSearch(DEFAULT_MARKET_FILTERS)
    expect(search.toString()).toBe('')
    expect(marketFiltersToApiParams(DEFAULT_MARKET_FILTERS)).toEqual({
      sort: 'best_price',
      page: 1,
      per_page: 24,
    })
  })
})


describe('market taxonomy URL normalization', () => {
  it('normalizes mixed-case slug values on parse and serializes canonical snake_case URLs', () => {
    const parsed = parseMarketFilters(
      'sticker_type=Team&sticker_effect=Holo-Foil&tournament=IEM%20Rio%202022&team=Natus-Vincere',
    )
    expect(parsed.stickerType).toBe('team')
    expect(parsed.stickerEffect).toBe('holo_foil')
    expect(parsed.tournament).toBe('iem_rio_2022')
    expect(parsed.team).toBe('natus_vincere')
    const query = marketFiltersToSearch(parsed)
    expect(query.toString()).toContain('sticker_type=team')
    expect(query.toString()).toContain('sticker_effect=holo_foil')
    expect(query.toString()).toContain('tournament=iem_rio_2022')
    expect(query.toString()).toContain('team=natus_vincere')
    expect(parseMarketFilters(query)).toEqual(parsed)
  })

  it('normalizes raw filter objects during canonical serialization and API conversion', () => {
    const raw = {
      ...DEFAULT_MARKET_FILTERS,
      stickerType: 'IEM-Rio 2022',
      stickerEffect: 'Glitter',
      tournament: 'PGL-Copenhagen-2024',
      team: '00 Nation',
    }
    const query = marketFiltersToSearch(raw)
    expect(query.get('sticker_type')).toBe('iem_rio_2022')
    expect(query.get('sticker_effect')).toBe('glitter')
    expect(query.get('tournament')).toBe('pgl_copenhagen_2024')
    expect(query.get('team')).toBe('00_nation')
    expect(marketFiltersToApiParams(raw)).toMatchObject({
      sticker_type: 'iem_rio_2022',
      sticker_effect: 'glitter',
      tournament: 'pgl_copenhagen_2024',
      team: '00_nation',
    })
    expect(activeMarketFilterCount(raw)).toBe(4)
    const blankSeparators = parseMarketFilters(
      'sticker_type=---&sticker_effect=%20&tournament=---&team=%20',
    )
    expect(blankSeparators.stickerType).toBe('')
    expect(blankSeparators.stickerEffect).toBe('')
    expect(blankSeparators.tournament).toBe('')
    expect(blankSeparators.team).toBe('')
    expect(activeMarketFilterCount(blankSeparators)).toBe(0)
  })
})
