import { useEffect, useEffectEvent, useState } from 'react'

export interface KeyedAsyncResult<T> {
  data: T | null
  error: unknown
  loading: boolean
}

interface KeyedAsyncState<T> {
  key: string
  data: T | null
  error: unknown
  loading: boolean
}

/**
 * Runs a debounced async request keyed by `requestKey` (pass `null` when
 * inactive). State is reset during render when the key changes, and only
 * async callbacks write results, so effects never call setState synchronously.
 * `requestKey` must include every request-affecting input and stay stable
 * across unrelated renders; `load` closures are read through an Effect Event,
 * and `onData` runs once for each uncancelled response.
 */
export function useKeyedAsync<T>(
  requestKey: string | null,
  load: (() => Promise<T>) | null,
  delayMs = 0,
  onData?: (data: T) => void,
): KeyedAsyncResult<T> {
  const key = requestKey ?? ''
  const active = key !== '' && load != null
  const [state, setState] = useState<KeyedAsyncState<T>>(() => ({
    key,
    data: null,
    error: null,
    loading: active,
  }))
  if (state.key !== key) {
    setState({ key, data: null, error: null, loading: active })
  }
  const runLoad = useEffectEvent((): Promise<T> | null => (load ? load() : null))
  const handleData = useEffectEvent((data: T) => {
    onData?.(data)
  })
  useEffect(() => {
    if (!active) {
      return
    }
    let cancelled = false
    const run = () => {
      const pending = runLoad()
      if (!pending) {
        return
      }
      pending.then(
        (data) => {
          if (!cancelled) {
            handleData(data)
            setState({ key, data, error: null, loading: false })
          }
        },
        (error: unknown) => {
          if (!cancelled) {
            setState({ key, data: null, error, loading: false })
          }
        },
      )
    }
    if (delayMs > 0) {
      const timer = window.setTimeout(run, delayMs)
      return () => {
        cancelled = true
        window.clearTimeout(timer)
      }
    }
    run()
    return () => {
      cancelled = true
    }
  }, [active, key, delayMs])
  const current = state.key === key ? state : { data: null, error: null, loading: active }
  return { data: current.data, error: current.error, loading: current.loading }
}
