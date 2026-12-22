import { useState } from 'react'

/**
 * React's supported "adjust state when props change" pattern: runs `reset`
 * during render on mount and once per key transition instead of inside an
 * effect, avoiding a stale commit and the cascading render that
 * `set-state-in-effect` flags. Callbacks must only update state in the calling
 * component (no side effects, network calls, or parent callbacks); use an
 * effect for external synchronization.
 */
export function useResetOnChange<T>(key: T, reset: () => void): void {
  const [state, setState] = useState<{ key: T; mounted: boolean }>({ key, mounted: false })
  if (!state.mounted || !Object.is(state.key, key)) {
    setState({ key, mounted: true })
    reset()
  }
}
