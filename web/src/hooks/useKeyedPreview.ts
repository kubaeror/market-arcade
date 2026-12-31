import { useCallback, useState } from 'react'

import { useKeyedAsync, type KeyedAsyncResult } from './useKeyedAsync'

export interface KeyedPreviewOptions {
  delayMs?: number
}

export interface KeyedPreviewResult<T> extends KeyedAsyncResult<T> {
  reloadNonce: number
  reload: () => void
  resetReload: () => void
}

/**
 * Keyed async preview with an internal reload nonce. Composes the request key
 * as `${requestKey}:${reloadNonce}` when `requestKey` is non-null so `reload`
 * forces a fresh request; `resetReload` restores the initial nonce.
 */
export function useKeyedPreview<T>(
  requestKey: string | null,
  load: (() => Promise<T>) | null,
  options?: KeyedPreviewOptions,
): KeyedPreviewResult<T> {
  const [reloadNonce, setReloadNonce] = useState(0)
  const delayMs = options?.delayMs ?? 0
  const key = requestKey != null ? `${requestKey}:${reloadNonce}` : null
  const result = useKeyedAsync<T>(key, requestKey != null ? load : null, delayMs)
  const reload = useCallback(() => setReloadNonce((value) => value + 1), [])
  const resetReload = useCallback(() => setReloadNonce(0), [])
  return { ...result, reloadNonce, reload, resetReload }
}
