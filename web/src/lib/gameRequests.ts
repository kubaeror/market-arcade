/** Pure idempotency/retry helpers for game mutations (components own React state). */

import { ApiError, isApiError } from '../api/client'

export interface PendingGameRequest<T> {
  body: T
  key: string
}

let fallbackCounter = 0

/** Generates a fresh idempotency key with a deterministic-ish fallback when
 * `crypto.randomUUID` is unavailable (older browsers, non-secure contexts). */
export function newGameIdempotencyKey(): string {
  const cryptoObj = globalThis.crypto
  if (cryptoObj && typeof cryptoObj.randomUUID === 'function') {
    return cryptoObj.randomUUID()
  }
  fallbackCounter += 1
  const random = Math.random().toString(36).slice(2, 12)
  const now = Date.now().toString(36)
  return `game-${now}-${fallbackCounter.toString(36)}-${random}`
}

/** Whether a mutation failure may have been applied server-side (safe to retry
 * with the same idempotency key). 4xx validation/business errors are not. */
export function isAmbiguousGameMutationError(error: unknown): boolean {
  if (isApiError(error) || error instanceof ApiError) {
    const status = (error as { status: number }).status
    const code = (error as { code: string }).code
    return status === 0 || status >= 500 || code === 'timeout'
  }
  if (error != null && typeof error === 'object') {
    const record = error as { name?: unknown; message?: unknown; status?: unknown }
    const name = typeof record.name === 'string' ? record.name.toLowerCase() : ''
    const message = typeof record.message === 'string' ? record.message.toLowerCase() : ''
    if (name === 'timeouterror') {
      return true
    }
    if (name === 'aborterror') {
      return false
    }
    if (typeof record.status === 'number') {
      if (record.status === 0 || record.status >= 500) {
        return true
      }
      if (record.status >= 400 && record.status < 500) {
        return false
      }
    }
    if (message.includes('timeout') || message.includes('timed out')) {
      return true
    }
    if (message.includes('failed to fetch') || message.includes('network')) {
      return true
    }
  }
  return false
}

export function shouldRetryWithSameKey(error: unknown): boolean {
  return isAmbiguousGameMutationError(error)
}

export function createPendingGameRequest<T>(body: T): PendingGameRequest<T> {
  return { body, key: newGameIdempotencyKey() }
}

function sameBody(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) {
    return true
  }
  try {
    return JSON.stringify(left) === JSON.stringify(right)
  } catch {
    return false
  }
}

/** Reuses the pending key while the intended request body is unchanged;
 * changing user input allocates a fresh key. */
export function resolveGameRequest<T>(
  pending: PendingGameRequest<T> | null,
  body: T,
): PendingGameRequest<T> {
  if (pending && sameBody(pending.body, body)) {
    return pending
  }
  return createPendingGameRequest(body)
}

/** Keeps the pending request only for ambiguous transport/5xx failures so a
 * retry reuses the key; predictable 4xx responses clear it for a fresh key. */
export function pendingRequestAfterError<T>(
  pending: PendingGameRequest<T> | null,
  error: unknown,
): PendingGameRequest<T> | null {
  if (!pending) {
    return null
  }
  return shouldRetryWithSameKey(error) ? pending : null
}
