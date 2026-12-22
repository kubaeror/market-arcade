import { QueryClient } from '@tanstack/react-query'

/**
 * Query freshness tiers. Live market/world data relies on SSE tick/revision
 * invalidations plus short stale windows; static catalog/content reads keep
 * cached results across route mounts and are still invalidated by revision
 * events when the server data actually changes.
 */
export const QUERY_STALE_MS = {
  /** Default for live world/market queries. */
  live: 1_000,
  /** Static catalog metadata (bootstrap categories/clock, facets). */
  catalog: 5 * 60_000,
  /** Slow-changing reference content (contacts, news archives, paths). */
  staticContent: 60_000,
  /** Semi-static profile/venue reference lists. */
  reference: 30_000,
  /** Profile list/cards refreshed on mutations. */
  profile: 10_000,
} as const

/** Retries transient failures; 4xx client errors fail immediately. */
export function shouldRetryQuery(failureCount: number, error: unknown): boolean {
  if (error instanceof Error && 'status' in error) {
    const status = (error as { status?: number }).status
    if (status && status >= 400 && status < 500) {
      return false
    }
  }
  return failureCount < 2
}

export function createQueryClient() {
  return new QueryClient({
    defaultOptions: {
      queries: {
        retry: shouldRetryQuery,
        // Live SSE invalidations keep data fresh; focus refetches are noisy for
        // a world that updates independently of tab focus.
        refetchOnWindowFocus: false,
        staleTime: QUERY_STALE_MS.live,
      },
      mutations: {
        retry: false,
      },
    },
  })
}
