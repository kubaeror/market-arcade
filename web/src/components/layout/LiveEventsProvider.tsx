import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import type { SseEvent, WorldStatusResponse } from '../../api/types'
import { useWorldStatus } from '../../hooks/queries'
import { EventStreamContext, type ConnectionState } from '../../hooks/useEventStream'
import {
  LiveInvalidationScheduler,
  invalidateForScope,
} from '../../lib/liveInvalidation'

/**
 * Polling fallback bridge: always observes `/api/world/status` (fast while
 * catching up or disconnected). A revision change from polling invalidates
 * dependent queries, matching SSE revision behaviour.
 */
function StatusRevisionBridge({
  sseRevision,
}: {
  sseRevision: { current: number | null }
}) {
  const queryClient = useQueryClient()
  const { data } = useWorldStatus()
  const previous = useRef<number | null>(null)
  useEffect(() => {
    const revision = data?.revision
    if (revision == null) {
      return
    }
    if (previous.current != null && previous.current !== revision) {
      // Revisions written by SSE frames are already handled by the
      // LiveInvalidationScheduler (throttled/scoped for ticks, fast for
      // mutation revision events). Only a revision observed from polling /
      // refetching (not equal to the last SSE revision) is treated as a
      // missed-event reconciliation trigger.
      if (sseRevision.current !== revision) {
        invalidateForScope(queryClient, 'revision')
      }
    }
    previous.current = revision
  }, [data?.revision, queryClient, sseRevision])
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
  const [connection, setConnection] = useState<ConnectionState>(() =>
    typeof EventSource === 'undefined' ? 'polling' : 'connecting',
  )
  const [lastEventAt, setLastEventAt] = useState<number | null>(null)
  const [lastRevision, setLastRevision] = useState<number | null>(null)
  const sseRevisionRef = useRef<number | null>(null)
  useEffect(() => {
    if (typeof EventSource === 'undefined') {
      return
    }
    let source: EventSource | null = null
    let disposed = false
    let retryTimer: number | null = null
    const scheduler = new LiveInvalidationScheduler(queryClient)

    const scheduleInvalidation = (kind: 'tick' | 'revision' | 'session') => {
      scheduler.schedule(kind)
    }

    const handleEvent = (event: SseEvent) => {
      setLastEventAt(Date.now())
      if (typeof event.revision === 'number') {
        sseRevisionRef.current = event.revision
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
      scheduler.dispose()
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
      <StatusRevisionBridge sseRevision={sseRevisionRef} />
      {children}
    </EventStreamContext.Provider>
  )
}
