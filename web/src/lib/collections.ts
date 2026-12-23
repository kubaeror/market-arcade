import type { CollectionSummary } from '../api/types'

export type CollectionStatusFilter = 'all' | 'completed' | 'in_progress' | 'missing'

export type CollectionStatus = Exclude<CollectionStatusFilter, 'all'>

/** Classifies one collection card for album filters. Anonymous reads (`progress`
 * null) count as missing/not started rather than completed. */
export function collectionStatus(collection: CollectionSummary): CollectionStatus {
  if (!collection.progress) {
    return 'missing'
  }
  if (collection.progress.completed) {
    return 'completed'
  }
  return collection.progress.owned_distinct > 0 ? 'in_progress' : 'missing'
}

export function collectionStatusCounts(
  collections: CollectionSummary[],
): Record<CollectionStatus, number> {
  const counts: Record<CollectionStatus, number> = {
    completed: 0,
    in_progress: 0,
    missing: 0,
  }
  for (const collection of collections) {
    counts[collectionStatus(collection)] += 1
  }
  return counts
}

/** Client-side album filter over collection name, category names and preview
 * item names; matching is case-insensitive substring. */
export function filterCollections(
  collections: CollectionSummary[],
  status: CollectionStatusFilter,
  query: string,
): CollectionSummary[] {
  const needle = query.trim().toLowerCase()
  return collections.filter((collection) => {
    if (status !== 'all' && collectionStatus(collection) !== status) {
      return false
    }
    if (!needle) {
      return true
    }
    const haystack = [
      collection.name,
      collection.release_date ?? '',
      ...collection.categories.map((category) => category.category_name),
      ...collection.preview_items.map((item) => item.name),
    ]
      .join(' ')
      .toLowerCase()
    return haystack.includes(needle)
  })
}
