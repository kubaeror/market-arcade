import { QueryClient, QueryClientProvider, useQueryClient } from '@tanstack/react-query'
import { act, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { WorldStatusResponse } from '../../api/types'
import { queryKeys } from '../../api/queryKeys'
import { useWorldStatus } from '../../hooks/queries'
import { LIVE_INVALIDATION_DELAYS_MS } from '../../lib/liveInvalidation'
import { LiveEventsProvider } from './LiveEventsProvider'

const statusFixture = {
  world_time_ms: 1_000,
  revision: 1,
  server_time_ms: 1_000,
  active_session: null,
  active_profile_id: null,
  active_profile_name: null,
  speed: 1,
  session_ended_at_ms: null,
  catching_up: false,
  ticks_processed: 0,
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  last_catchup: null,
  week_index: 1,
  day_index: 1,
  active_event_kinds: [],
  active_events: [],
  active_booms: [],
  active_boom_kinds: [],
  campaign_summary: {},
  macro_state: {},
  macro_modifiers: {},
  catchup_progress: null,
  regime: 'calm',
  regime_probabilities_bps: {},
  index_summary: {},
} as unknown as WorldStatusResponse

function jsonResponse(body: unknown) {
  return {
    ok: true,
    status: 200,
    text: async () => JSON.stringify(body),
  } as Response
}

class MockEventSource {
  static readonly CLOSED = 2
  static readonly instances: MockEventSource[] = []

  readonly url: string
  readyState = 1
  onopen: ((event: Event) => void) | null = null
  onmessage: ((event: MessageEvent) => void) | null = null
  onerror: ((event: Event) => void) | null = null

  constructor(url: string) {
    this.url = url
    MockEventSource.instances.push(this)
  }

  emit(payload: unknown) {
    this.onmessage?.({ data: JSON.stringify(payload) } as MessageEvent)
  }

  close() {
    this.readyState = MockEventSource.CLOSED
  }
}

function StatusProbe() {
  const { data } = useWorldStatus()
  return <div data-testid="revision">{data?.revision ?? 'none'}</div>
}

function CacheSeed() {
  const queryClient = useQueryClient()
  if (!queryClient.getQueryData(['market', 'items', {}])) {
    queryClient.setQueryData(['market', 'items', {}], { items: [] })
    queryClient.setQueryData(['market', 'lookup', ['sku_a']], { items: [], missing: [] })
    queryClient.setQueryData(['market', 'facets'], {})
    queryClient.setQueryData(['offline-report'], {})
    queryClient.setQueryData(['quests'], {})
  }
  return null
}

async function flushPromises() {
  await act(async () => {
    await Promise.resolve()
    await Promise.resolve()
  })
}

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  MockEventSource.instances.length = 0
})

describe('LiveEventsProvider status bridge integration', () => {
  it('patches tick revisions without bypassing the throttled tick invalidation', async () => {
    vi.useFakeTimers()
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    client.setQueryData(queryKeys.status, statusFixture)
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/world/status')) {
        return jsonResponse(statusFixture)
      }
      return jsonResponse({ error: { code: 'not_found', message: `unmocked ${url}` } })
    })
    vi.stubGlobal('fetch', fetchMock)
    vi.stubGlobal('EventSource', MockEventSource)
    render(
      <QueryClientProvider client={client}>
        <LiveEventsProvider>
          <CacheSeed />
          <StatusProbe />
        </LiveEventsProvider>
      </QueryClientProvider>,
    )
    await flushPromises()
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0)
    })
    expect(screen.getByTestId('revision').textContent).toBe('1')
    const source = MockEventSource.instances[0]
    expect(source?.url).toBe('/api/events')
    await act(async () => {
      source?.onopen?.(new Event('open'))
    })
    await flushPromises()
    const spy = vi.spyOn(client, 'invalidateQueries')

    // A tick SSE frame patches the status revision immediately.
    await act(async () => {
      source?.emit({ type: 'tick', revision: 2, world_time_ms: 2_000, ticks: 1 })
    })
    await flushPromises()
    expect(screen.getByTestId('revision').textContent).toBe('2')

    // No immediate broad revision invalidation from the polling bridge.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000)
    })
    expect(spy).not.toHaveBeenCalled()

    // The tick scheduler still runs scoped invalidation after 4 s.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(LIVE_INVALIDATION_DELAYS_MS.tick - 1_000)
    })
    expect(spy).toHaveBeenCalledTimes(1)
    const tickPredicate = spy.mock.calls[0]?.[0]?.predicate as unknown as (query: {
      queryKey: unknown[]
    }) => boolean
    expect(tickPredicate({ queryKey: ['market', 'items', {}] })).toBe(true)
    expect(tickPredicate({ queryKey: ['market', 'lookup', ['sku_a']] })).toBe(true)
    expect(tickPredicate({ queryKey: ['market', 'facets'] })).toBe(false)
    expect(tickPredicate({ queryKey: ['offline-report'] })).toBe(false)
    expect(tickPredicate({ queryKey: ['world', 'status'] })).toBe(false)

    // A mutation/notification revision event remains fast and broad (minus
    // static/status skip roots).
    await act(async () => {
      source?.emit({ type: 'revision', revision: 3, world_time_ms: 3_000 })
    })
    await flushPromises()
    expect(screen.getByTestId('revision').textContent).toBe('3')
    await act(async () => {
      await vi.advanceTimersByTimeAsync(LIVE_INVALIDATION_DELAYS_MS.revision)
    })
    expect(spy).toHaveBeenCalledTimes(2)
    const revisionPredicate = spy.mock.calls[1]?.[0]?.predicate as unknown as (query: {
      queryKey: unknown[]
    }) => boolean
    expect(revisionPredicate({ queryKey: ['quests'] })).toBe(true)
    expect(revisionPredicate({ queryKey: ['bootstrap'] })).toBe(false)
    expect(revisionPredicate({ queryKey: ['world', 'status'] })).toBe(false)

    // Catch-up progress patches also update revision without triggering the
    // bridge's missed-event invalidation.
    await act(async () => {
      source?.emit({
        type: 'catchup_progress',
        revision: 4,
        world_time_ms: 3_500,
        progress_bps: 5_000,
        total_ticks: 10,
        processed_ticks: 5,
      })
    })
    await flushPromises()
    expect(screen.getByTestId('revision').textContent).toBe('4')
    await act(async () => {
      await vi.advanceTimersByTimeAsync(500)
    })
    expect(spy).toHaveBeenCalledTimes(2)

    // A revision observed from polling (not matching the last SSE revision)
    // still invalidates promptly, preserving the fallback bridge.
    await act(async () => {
      client.setQueryData(queryKeys.status, {
        ...statusFixture,
        revision: 5,
      } as WorldStatusResponse)
      await vi.advanceTimersByTimeAsync(0)
    })
    await flushPromises()
    expect(spy).toHaveBeenCalledTimes(3)
    const polledPredicate = spy.mock.calls[2]?.[0]?.predicate as unknown as (query: {
      queryKey: unknown[]
    }) => boolean
    expect(polledPredicate({ queryKey: ['quests'] })).toBe(true)
    expect(polledPredicate({ queryKey: ['world', 'status'] })).toBe(false)
  })
})
