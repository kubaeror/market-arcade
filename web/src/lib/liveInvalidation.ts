import type { QueryClient } from '@tanstack/react-query'

export type LiveInvalidationScope = 'tick' | 'revision' | 'session'
export type LiveInvalidationKind = LiveInvalidationScope

/** Cadence/throttle windows for SSE-driven query invalidation. */
export const LIVE_INVALIDATION_DELAYS_MS: Record<LiveInvalidationKind, number> = {
  tick: 4_000,
  revision: 250,
  session: 60,
}

/** Roots that poll/refresh explicitly or are admin-only and never refetch on live events. */
export const SKIP_INVALIDATION_ROOTS = new Set([
  'bootstrap',
  'screener',
  'operator',
  'trade-journal',
])

/** Low-churn roots (profile/admin/static data) skipped by tick-driven invalidation. */
export const TICK_STATIC_ROOTS = new Set([
  'profiles',
  'offline-report',
  'pedigree',
  'collections',
  'hall-of-fame',
  'contacts',
  'quests',
  'paths',
  'journal',
])

/** Returns whether a live event of `scope` should invalidate `queryKey`. */
export function shouldInvalidateQuery(
  scope: LiveInvalidationScope | 'all',
  queryKey: readonly unknown[],
): boolean {
  if (scope === 'all' || scope === 'session') {
    return true
  }
  const root = queryKey[0]
  if (typeof root === 'string' && SKIP_INVALIDATION_ROOTS.has(root)) {
    return false
  }
  // The world status query is patched directly from SSE tick/revision frames
  // (and polled on its own interval); invalidating it here would immediately
  // refetch status and, through the polling bridge, re-trigger broad
  // invalidation on every tick. Polling fallback still reconciles missed
  // revisions because LiveEventsProvider only marks revisions it patched.
  if (root === 'world') {
    return false
  }
  if (scope === 'revision') {
    return true
  }
  if (typeof root === 'string' && TICK_STATIC_ROOTS.has(root)) {
    return false
  }
  if (root === 'market' && queryKey[1] === 'facets') {
    return false
  }
  return true
}

/** Invalidates cached queries for one event scope. */
export function invalidateForScope(
  queryClient: QueryClient,
  scope: LiveInvalidationScope | 'all',
): void {
  if (scope === 'all' || scope === 'session') {
    void queryClient.invalidateQueries()
    return
  }
  void queryClient.invalidateQueries({
    predicate: (query) => shouldInvalidateQuery(scope, query.queryKey),
  })
}

const PRIORITY: Record<LiveInvalidationKind, number> = {
  tick: 0,
  revision: 1,
  session: 2,
}

/** Coalesces rapid SSE events into one throttled query invalidation. */
export class LiveInvalidationScheduler {
  private readonly queryClient: QueryClient
  private timer: ReturnType<typeof setTimeout> | null = null
  private pending: LiveInvalidationKind | null = null
  private disposed = false

  constructor(queryClient: QueryClient) {
    this.queryClient = queryClient
  }

  schedule(kind: LiveInvalidationKind): void {
    if (this.disposed) {
      return
    }
    if (this.timer != null) {
      const current = this.pending ?? kind
      if (PRIORITY[kind] <= PRIORITY[current]) {
        return
      }
      clearTimeout(this.timer)
      this.timer = null
    }
    if (!this.pending || PRIORITY[kind] >= PRIORITY[this.pending]) {
      this.pending = kind
    }
    const delay = LIVE_INVALIDATION_DELAYS_MS[this.pending ?? kind]
    this.timer = setTimeout(() => {
      const pending = this.pending
      this.timer = null
      this.pending = null
      if (!pending || this.disposed) {
        return
      }
      if (pending === 'session') {
        invalidateForScope(this.queryClient, 'all')
      } else if (pending === 'revision') {
        invalidateForScope(this.queryClient, 'revision')
      } else {
        invalidateForScope(this.queryClient, 'tick')
      }
    }, delay)
  }

  /**
   * Cancels any pending throttled invalidation and immediately invalidates all
   * active queries (used for `resync_required` after an SSE gap/overflow).
   */
  resync(): void {
    if (this.disposed) {
      return
    }
    if (this.timer != null) {
      clearTimeout(this.timer)
      this.timer = null
    }
    this.pending = null
    invalidateForScope(this.queryClient, 'all')
  }

  dispose(): void {
    this.disposed = true
    if (this.timer != null) {
      clearTimeout(this.timer)
      this.timer = null
    }
    this.pending = null
  }
}
