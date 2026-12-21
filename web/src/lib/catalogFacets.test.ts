import { describe, expect, it } from 'vitest'

import {
  COLLECTION_OPTIONS,
  facetVocabularyFromApi,
  RARITY_OPTIONS,
  WEAR_OPTIONS,
} from './catalogFacets'

describe('facet vocabulary from /api/market/facets', () => {
  it('uses API labels/counts instead of the static fallback lists', () => {
    const vocab = facetVocabularyFromApi({
      wears: [{ id: 'ft', name: 'Field-Tested (API)', count: 10 }],
      editions: [{ id: 'stattrak', name: 'StatTrak™ (API)', count: 3 }],
      rarities: [{ id: 'rarity_brand_new', name: 'Custom Rarity', color: '#123456', count: 2 }],
      collections: [{ id: 'collection-set-api', name: 'The API Collection', count: 1 }],
    })
    expect(vocab.wears).toEqual([{ value: 'ft', label: 'Field-Tested (API)' }])
    expect(vocab.editions).toEqual([{ value: 'stattrak', label: 'StatTrak™ (API)' }])
    expect(vocab.rarities).toEqual([
      { value: 'rarity_brand_new', label: 'Custom Rarity', color: '#123456' },
    ])
    expect(vocab.collections).toEqual([
      { value: 'collection-set-api', label: 'The API Collection' },
    ])
  })

  it('falls back to static launch-catalog labels when the endpoint is unavailable or empty', () => {
    const fallback = facetVocabularyFromApi(undefined)
    expect(fallback.wears).toEqual(WEAR_OPTIONS)
    expect(fallback.rarities).toEqual(RARITY_OPTIONS)
    expect(fallback.collections).toEqual(COLLECTION_OPTIONS)
    const empty = facetVocabularyFromApi({ wears: [], editions: [], rarities: [], collections: [] })
    expect(empty.wears).toEqual(WEAR_OPTIONS)
  })
})
