import { describe, expect, it } from 'vitest'

import type { CollectionSummary } from '../api/types'
import { collectionStatus, collectionStatusCounts, filterCollections } from './collections'

function collection(overrides: Partial<CollectionSummary> = {}): CollectionSummary {
  return {
    id: 'collection-a',
    name: 'The Alpha Collection',
    release_date: '2024-01-02',
    item_count: 3,
    categories: [{ category: 'rifles', category_name: 'Rifles', count: 3 }],
    preview_items: [
      {
        base_id: 'skin-a',
        name: 'AK-47 | Alpha',
        image: 'skin-a.webp',
        category: 'rifles',
        rarity: 'rarity_rare_weapon',
        rarity_name: 'Mil-Spec Grade',
        rarity_color: '#4b69ff',
      },
    ],
    progress: {
      owned_distinct: 1,
      total_distinct: 3,
      owned_units: 2,
      completion_bps: 3333,
      completed: false,
    },
    ...overrides,
  }
}

describe('collection album model helpers', () => {
  it('classifies completed, in-progress, missing and anonymous collections', () => {
    expect(collectionStatus(collection())).toBe('in_progress')
    expect(
      collectionStatus(
        collection({
          progress: {
            owned_distinct: 3,
            total_distinct: 3,
            owned_units: 3,
            completion_bps: 10_000,
            completed: true,
          },
        }),
      ),
    ).toBe('completed')
    expect(
      collectionStatus(
        collection({
          progress: {
            owned_distinct: 0,
            total_distinct: 3,
            owned_units: 0,
            completion_bps: 0,
            completed: false,
          },
        }),
      ),
    ).toBe('missing')
    expect(
      collectionStatus(
        collection({
          progress: {
            owned_distinct: 0,
            total_distinct: 0,
            owned_units: 0,
            completion_bps: 0,
            completed: false,
          },
        }),
      ),
    ).toBe('missing')
    expect(collectionStatus(collection({ progress: null }))).toBe('missing')
  })

  it('counts statuses and filters by status plus search over names/categories/items', () => {
    const completed = collection({
      id: 'b',
      name: 'The Beta Collection',
      preview_items: [
        {
          base_id: 'skin-b',
          name: 'AK-47 | Beta',
          image: 'skin-b.webp',
          category: 'rifles',
          rarity: 'rarity_rare_weapon',
          rarity_name: 'Mil-Spec Grade',
          rarity_color: '#4b69ff',
        },
      ],
      progress: {
        owned_distinct: 3,
        total_distinct: 3,
        owned_units: 3,
        completion_bps: 10_000,
        completed: true,
      },
    })
    const missing = collection({
      id: 'c',
      name: 'The Gamma Collection',
      categories: [{ category: 'stickers', category_name: 'Stickers', count: 3 }],
      preview_items: [
        {
          base_id: 'sticker-a',
          name: 'Sticker | Banana',
          image: 'sticker-a.webp',
          category: 'stickers',
          rarity: 'rarity_mythical',
          rarity_name: 'Remarkable',
          rarity_color: '#8847ff',
        },
      ],
      progress: {
        owned_distinct: 0,
        total_distinct: 3,
        owned_units: 0,
        completion_bps: 0,
        completed: false,
      },
    })
    const first = collection()
    const all = [first, completed, missing]
    expect(collectionStatusCounts(all)).toEqual({
      completed: 1,
      in_progress: 1,
      missing: 1,
    })
    expect(filterCollections(all, 'in_progress', '').map((row) => row.id)).toEqual(['collection-a'])
    expect(filterCollections(all, 'all', 'banana').map((row) => row.id)).toEqual(['c'])
    expect(filterCollections(all, 'all', 'stickers').map((row) => row.id)).toEqual(['c'])
    expect(filterCollections(all, 'all', 'alpha').map((row) => row.id)).toEqual(['collection-a'])
    expect(filterCollections(all, 'completed', 'alpha')).toEqual([])
  })
})
