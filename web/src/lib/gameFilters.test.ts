import { describe, expect, it } from 'vitest'

import {
  DEFAULT_GAME_FILTERS,
  gameFiltersToApiParams,
  gameFiltersToSearch,
  parseGameFilters,
} from './gameFilters'

describe('gameFilters URL codecs', () => {
  it('parses defaults and repairs invalid values', () => {
    expect(parseGameFilters('')).toEqual(DEFAULT_GAME_FILTERS)
    expect(
      parseGameFilters(
        'family=nope&rarity=superrare&pool_type=all&season=bad%20season&available=maybe&event_tag=flash:x&sort=nonsense&order=sideways&favorites=0&view=table',
      ),
    ).toEqual(DEFAULT_GAME_FILTERS)
  })

  it('roundtrips every exact server filter key and local view/favorites state', () => {
    const filters = parseGameFilters(
      'family=coinflip_50_50&season=winter&available=true&rarity=legendary&pool_type=glove_only&event_tag=world_event:major&sort=price&order=desc&favorites=1&view=list',
    )
    expect(filters).toEqual({
      family: 'coinflip_50_50',
      season: 'winter',
      available: 'true',
      rarity: 'legendary',
      pool_type: 'glove_only',
      event_tag: 'world_event:major',
      sort: 'price',
      order: 'desc',
      favorites: true,
      view: 'list',
    })
    const params = gameFiltersToSearch(filters)
    expect([...params.keys()]).toEqual([
      'family',
      'season',
      'available',
      'rarity',
      'pool_type',
      'event_tag',
      'sort',
      'order',
      'favorites',
      'view',
    ])
    expect(gameFiltersToSearch(parseGameFilters(params)).toString()).toBe(params.toString())
    expect(parseGameFilters(gameFiltersToSearch(filters))).toEqual(filters)
  })

  it('keeps partial event-tag drafts in URL state and sends only syntactically valid tags to the API', () => {
    const partialPrefix = parseGameFilters('event_tag=world_event:')
    expect(partialPrefix.event_tag).toBe('world_event:')
    expect(gameFiltersToSearch(partialPrefix).get('event_tag')).toBe('world_event:')
    expect(gameFiltersToApiParams(partialPrefix).event_tag).toBeUndefined()
    expect(parseGameFilters('event_tag=boom:').event_tag).toBe('boom:')
    expect(parseGameFilters('event_tag=w').event_tag).toBe('w')
    expect(gameFiltersToApiParams(parseGameFilters('event_tag=w')).event_tag).toBeUndefined()

    const typed = parseGameFilters('event_tag=world_event:ma')
    expect(typed.event_tag).toBe('world_event:ma')
    expect(gameFiltersToSearch(typed).get('event_tag')).toBe('world_event:ma')
    const complete = parseGameFilters('event_tag=world_event:major')
    expect(complete.event_tag).toBe('world_event:major')
    expect(gameFiltersToApiParams(complete).event_tag).toBe('world_event:major')
    expect(parseGameFilters('event_tag=flash:x').event_tag).toBe('')
  })

  it('omits defaults from serialized URLs and API params', () => {
    const empty = gameFiltersToSearch(DEFAULT_GAME_FILTERS)
    expect(empty.toString()).toBe('')
    expect(gameFiltersToApiParams(DEFAULT_GAME_FILTERS)).toEqual({
      sort: 'rarity',
      order: 'asc',
    })
    const api = gameFiltersToApiParams({
      ...DEFAULT_GAME_FILTERS,
      family: 'chance_1',
      season: 'spring',
      available: 'false',
      rarity: 'epic',
      pool_type: 'sticker_only',
      event_tag: 'boom:sticker_boom',
      sort: 'name',
      order: 'desc',
      favorites: true,
      view: 'list',
    })
    expect(api).toEqual({
      family: 'chance_1',
      season: 'spring',
      available: false,
      rarity: 'epic',
      pool_type: 'sticker_only',
      event_tag: 'boom:sticker_boom',
      sort: 'name',
      order: 'desc',
    })
    expect('favorites' in api).toBe(false)
    expect('view' in api).toBe(false)
  })
})
