import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import type { SseEvent, WorldStatusResponse } from '../../api/types'
import { useWorldStatus } from '../../hooks/queries'
import { EventStreamContext, type ConnectionState } from '../../hooks/useEventStream'

// Screener and operator pages poll/refresh explicitly (heavy multi-request
// datasets and admin reads should not refetch on every simulation tick).
const SKIP_INVALIDATION_ROOTS = new Set(['bootstrap', 'screener', 'operator', 'trade-journal'])

function invalidateLiveQueries(queryClient: ReturnType<typeof useQueryClient>): void {
  void queryClient.invalidateQueries({
    predicate: (query) => {
      const root = query.queryKey[0]
      return typeof root !== 'string' || !SKIP_INVALIDATION_ROOTS.has(root)
    },
  })
}

/**
 * Polling fallback bridge: always observes `/api/world/status` (fast while
 * catching up or disconnected). A revision change from polling invalidates
 * dependent queries, matching SSE revision behaviour.
 */
function StatusRevisionBridge() {
  const queryClient = useQueryClient()
  const { data } = useWorldStatus()
  const previous = useRef<number | null>(null)
  useEffect(() => {
    if (data?.revision == null) {
      return
    }
    if (previous.current != null && previous.current !== data.revision) {
      invalidateLiveQueries(queryClient)
    }
    previous.current = data.revision
  }, [data?.revision, queryClient])
  return null
}

/**
 * Connects to `/api/events` (SSE), tracks connection health, throttles query
 * invalidation on rapid tick events, and mirrors world clock fields into the
 * cached status query. When the stream is unavailable the status query falls
 * back to polling.
 */
export function LiveEventsProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient()
  const [connection, setConnection] = useState<ConnectionState>('connecting')
  const [lastEventAt, setLastEventAt] = useState<number | null>(null)
  const [lastRevision, setLastRevision] = useState<number | null>(null)
  const pendingTimer = useRef<number | null>(null)
  const pendingKind = useRef<'tick' | 'revision' | 'session' | null>(null)

  useEffect(() => {
    if (typeof EventSource === 'undefined') {
      setConnection('polling')
      return
    }
    let source: EventSource | null = null
    let disposed = false
    let retryTimer: number | null = null

    const scheduleInvalidation = (kind: 'tick' | 'revision' | 'session') => {
      const priority = { tick: 0, revision: 1, session: 2 } as const
      if (!pendingKind.current || priority[kind] >= priority[pendingKind.current]) {
        pendingKind.current = kind
      }
      if (pendingTimer.current != null) {
        return
      }
      const delay = kind === 'session' ? 60 : kind === 'tick' ? 1_200 : 250
      pendingTimer.current = window.setTimeout(() => {
        const current = pendingKind.current
        pendingTimer.current = null
        pendingKind.current = null
        if (current === 'session') {
          void queryClient.invalidateQueries()
          return
        }
        invalidateLiveQueries(queryClient)
      }, delay)
    }

    const handleEvent = (event: SseEvent) => {
      setLastEventAt(Date.now())
      if (typeof event.revision === 'number') {
        setLastRevision(event.revision)
      }
      if (event.type === 'tick' || event.type === 'revision') {
        queryClient.setQueryData<WorldStatusResponse>(['world', 'status'], (current) => {
          if (!current) {
            return current
          }
          return {
            ...current,
            world_time_ms:
              typeof event.world_time_ms === 'number' ? event.world_time_ms : current.world_time_ms,
            revision: typeof event.revision === 'number' ? event.revision : current.revision,
          }
        })
        scheduleInvalidation(event.type === 'tick' ? 'tick' : 'revision')
      } else if (event.type === 'session') {
        scheduleInvalidation('session')
      } else if (event.type === 'notification' || event.type === 'offline_report') {
        scheduleInvalidation('revision')
      } else if (event.type === 'catchup_progress') {
        const progress = event as SseEvent & {
          processed_ticks?: number
          total_ticks?: number
          progress_bps?: number
          target_world_time_ms?: number
        }
        if (progress.progress_bps != null && progress.total_ticks != null) {
          queryClient.setQueryData<WorldStatusResponse>(['world', 'status'], (current) => {
            if (!current) {
              return current
            }
            return {
              ...current,
              catching_up: true,
              world_time_ms: progress.world_time_ms ?? current.world_time_ms,
              revision: progress.revision ?? current.revision,
              catchup_progress: {
                profile_id: current.catchup_progress?.profile_id ?? current.active_profile_id ?? '',
                total_ticks: progress.total_ticks ?? 0,
                processed_ticks: progress.processed_ticks ?? 0,
                progress_bps: progress.progress_bps ?? 0,
                world_time_ms: progress.world_time_ms ?? current.world_time_ms,
                target_world_time_ms:
                  progress.target_world_time_ms ?? current.world_time_ms,
                elapsed_real_ms: current.catchup_progress?.elapsed_real_ms ?? 0,
                game_ms: current.catchup_progress?.game_ms ?? 0,
                start_real_ms: current.catchup_progress?.start_real_ms ?? 0,
                target_real_ms: current.catchup_progress?.target_real_ms ?? 0,
              },
            }
          })
        }
      }
    }

    const connect = () => {
      if (disposed) {
        return
      }
      try {
        source = new EventSource('/api/events')
      } catch {
        setConnection('polling')
        return
      }
      source.onopen = () => {
        if (!disposed) {
          setConnection('connected')
        }
      }
      source.onmessage = (message) => {
        if (disposed) {
          return
        }
        try {
          const parsed = JSON.parse(message.data as string) as SseEvent
          if (parsed && typeof parsed.type === 'string') {
            handleEvent(parsed)
          }
        } catch {
          // Ignore malformed frames/keepalives; polling remains the fallback.
        }
      }
      source.onerror = () => {
        if (disposed) {
          return
        }
        setConnection('reconnecting')
        // EventSource auto-reconnects; if it closed permanently, reopen.
        if (source && source.readyState === EventSource.CLOSED) {
          source.close()
          retryTimer = window.setTimeout(connect, 3_000)
        }
      }
    }

    connect()

    return () => {
      disposed = true
      if (retryTimer != null) {
        window.clearTimeout(retryTimer)
      }
      if (pendingTimer.current != null) {
        window.clearTimeout(pendingTimer.current)
        pendingTimer.current = null
      }
      source?.close()
    }
  }, [queryClient])

  const value = useMemo(
    () => ({
      connection,
      lastEventAt,
      lastRevision,
    }),
    [connection, lastEventAt, lastRevision],
  )

  return (
    <EventStreamContext.Provider value={value}>
      <StatusRevisionBridge />
      {children}
    </EventStreamContext.Provider>
  )
}
