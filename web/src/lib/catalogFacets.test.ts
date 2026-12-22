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

  it('falls back to static expanded-catalog labels when the endpoint is unavailable or empty', () => {
    const fallback = facetVocabularyFromApi(undefined)
    expect(fallback.wears).toEqual(WEAR_OPTIONS)
    expect(fallback.rarities).toEqual(RARITY_OPTIONS)
    expect(fallback.collections).toEqual(COLLECTION_OPTIONS)
    const empty = facetVocabularyFromApi({ wears: [], editions: [], rarities: [], collections: [] })
    expect(empty.wears).toEqual(WEAR_OPTIONS)
    // Expanded catalog additions remain represented in the offline fallback.
    expect(RARITY_OPTIONS).toHaveLength(17)
    expect(COLLECTION_OPTIONS).toHaveLength(42)
    expect(fallback.rarities).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ value: 'rarity_rare_character', label: 'Distinguished' }),
        expect.objectContaining({ value: 'rarity_mythical_character', label: 'Exceptional' }),
        expect.objectContaining({ value: 'rarity_legendary_character', label: 'Superior' }),
        expect.objectContaining({ value: 'rarity_ancient_character', label: 'Master' }),
      ]),
    )
    expect(fallback.collections).toEqual(
      expect.arrayContaining([
        { value: 'collection-set-community-11', label: 'The Wildfire Collection' },
        { value: 'collection-set-kc-drboom', label: 'Dr Boom Charm Collection' },
        { value: 'collection-set-op11-characters', label: 'Operation Riptide Agents' },
        { value: 'collection-set-weapons-ii', label: 'The Arms Deal 2 Collection' },
      ]),
    )
  })
})
