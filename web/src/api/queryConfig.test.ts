import { describe, expect, it } from 'vitest'

import { ApiError } from './client'
import { createQueryClient, QUERY_STALE_MS, shouldRetryQuery } from './queryConfig'

describe('query client tuning', () => {
  it('keeps live defaults while avoiding window-focus refetches', () => {
    const client = createQueryClient()
    const defaults = client.getDefaultOptions()
    expect(defaults.queries?.refetchOnWindowFocus).toBe(false)
    expect(defaults.queries?.staleTime).toBe(QUERY_STALE_MS.live)
    expect(defaults.mutations?.retry).toBe(false)
    expect(typeof defaults.queries?.retry).toBe('function')
  })

  it('retries transient failures at most twice and never retries 4xx errors', () => {
    expect(shouldRetryQuery(0, new ApiError(404, 'not_found', 'missing'))).toBe(false)
    expect(shouldRetryQuery(0, new ApiError(409, 'session_active', 'busy'))).toBe(false)
    expect(shouldRetryQuery(0, new ApiError(500, 'server_error', 'boom'))).toBe(true)
    expect(shouldRetryQuery(1, new ApiError(502, 'bad_gateway', 'down'))).toBe(true)
    expect(shouldRetryQuery(2, new ApiError(503, 'unavailable', 'down'))).toBe(false)
    expect(shouldRetryQuery(0, new Error('network'))).toBe(true)
  })

  it('keeps static catalog/content freshness well above live data', () => {
    expect(QUERY_STALE_MS.catalog).toBeGreaterThanOrEqual(60_000)
    expect(QUERY_STALE_MS.staticContent).toBeGreaterThanOrEqual(QUERY_STALE_MS.reference)
    expect(QUERY_STALE_MS.reference).toBeGreaterThan(QUERY_STALE_MS.live)
    expect(QUERY_STALE_MS.profile).toBeGreaterThan(QUERY_STALE_MS.live)
  })
})
