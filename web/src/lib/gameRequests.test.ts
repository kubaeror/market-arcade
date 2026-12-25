import { afterEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '../api/client'
import {
  createPendingGameRequest,
  isAmbiguousGameMutationError,
  newGameIdempotencyKey,
  pendingRequestAfterError,
  resolveGameRequest,
  shouldRetryWithSameKey,
} from './gameRequests'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('gameRequests', () => {
  it('classifies network/status 0/5xx/timeouts as ambiguous and 4xx as non-ambiguous', () => {
    expect(isAmbiguousGameMutationError(new ApiError(0, 'network_error', 'offline'))).toBe(true)
    expect(isAmbiguousGameMutationError(new ApiError(500, 'internal_error', 'boom'))).toBe(true)
    expect(isAmbiguousGameMutationError(new ApiError(503, 'games_unavailable', 'down'))).toBe(true)
    expect(
      isAmbiguousGameMutationError(new DOMException('timed out', 'TimeoutError')),
    ).toBe(true)
    expect(isAmbiguousGameMutationError(new Error('request timeout'))).toBe(true)

    expect(
      isAmbiguousGameMutationError(new ApiError(400, 'insufficient_funds', 'no funds')),
    ).toBe(false)
    expect(
      isAmbiguousGameMutationError(new ApiError(409, 'game_case_unavailable_season', 'locked')),
    ).toBe(false)
    expect(isAmbiguousGameMutationError(new ApiError(422, 'invalid_request', 'bad'))).toBe(false)
    expect(isAmbiguousGameMutationError(new Error('validation failed'))).toBe(false)
    expect(isAmbiguousGameMutationError(null)).toBe(false)
    expect(shouldRetryWithSameKey(new ApiError(0, 'network_error', 'offline'))).toBe(true)
    expect(shouldRetryWithSameKey(new ApiError(400, 'invalid_request', 'bad'))).toBe(false)
  })

  it('generates unique idempotency keys with or without crypto.randomUUID', () => {
    const original = globalThis.crypto
    vi.stubGlobal('crypto', { ...original, randomUUID: () => '00000000-0000-4000-8000-000000000001' })
    expect(newGameIdempotencyKey()).toBe('00000000-0000-4000-8000-000000000001')

    vi.stubGlobal('crypto', {})
    const keys = new Set(Array.from({ length: 20 }, () => newGameIdempotencyKey()))
    expect(keys.size).toBe(20)
    for (const key of keys) {
      expect(key.length).toBeGreaterThan(8)
    }
  })

  it('reuses a pending key only for the same body and clears it after non-ambiguous errors', () => {
    const pending = createPendingGameRequest({ qty: 5 })
    expect(resolveGameRequest(pending, { qty: 5 })).toBe(pending)
    const changed = resolveGameRequest(pending, { qty: 10 })
    expect(changed.key).not.toBe(pending.key)
    expect(changed.body).toEqual({ qty: 10 })

    const ambiguous = new ApiError(0, 'network_error', 'offline')
    expect(pendingRequestAfterError(pending, ambiguous)).toBe(pending)
    expect(pendingRequestAfterError(pending, new ApiError(503, 'unavailable', 'down'))).toBe(
      pending,
    )
    expect(
      pendingRequestAfterError(pending, new ApiError(400, 'insufficient_funds', 'no funds')),
    ).toBeNull()
    expect(pendingRequestAfterError(null, ambiguous)).toBeNull()

    const fresh = createPendingGameRequest({ qty: 5 })
    expect(fresh.key).not.toBe(pending.key)
  })
})
