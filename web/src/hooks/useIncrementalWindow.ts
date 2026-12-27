import { useState } from 'react'

interface IncrementalWindowOptions {
  /** Total items currently available (client window or loaded server pages). */
  total: number
  /** Items revealed per "show more" step. */
  step: number
  /** Initial visible item count. */
  initial: number
  /** Changes (filter/sort/entity) reset the window to the first slice. */
  resetKey?: string
}

export interface IncrementalWindow {
  /** Current visible item count (always at least 1). */
  visibleCount: number
  /** Total items remaining hidden after the current window. */
  remaining: number
  /** Whether more items exist beyond the window. */
  hasMore: boolean
  /** One-based window slice number for status copy. */
  slice: number
  /** Reveals the next bounded window (never exceeds `total`). */
  showMore: () => void
}

function positiveInt(value: number, fallback: number): number {
  if (!Number.isFinite(value)) {
    return fallback
  }
  return Math.max(1, Math.trunc(value))
}

/**
 * Bounded client-side windowing for long lists without adding a virtualization
 * dependency. Server cursor pagination stays the source of truth for fetches;
 * this hook limits the rendered DOM slice and reveals deterministic batches.
 */
export function useIncrementalWindow({
  total,
  step,
  initial,
  resetKey = '',
}: IncrementalWindowOptions): IncrementalWindow {
  const safeStep = positiveInt(step, 10)
  const safeInitial = positiveInt(initial, safeStep)
  const safeTotal = Math.max(0, Number.isFinite(total) ? Math.trunc(total) : 0)
  const [state, setState] = useState({ resetKey, visible: safeInitial })
  const current =
    state.resetKey === resetKey ? state : { resetKey, visible: safeInitial }
  if (current !== state) {
    setState(current)
  }
  const visibleCount = safeTotal === 0 ? 0 : Math.max(1, current.visible)
  const remaining = Math.max(0, safeTotal - visibleCount)
  const hasMore = visibleCount < safeTotal
  const showMore = () => {
    setState((previous) => {
      const base = previous.resetKey === resetKey ? previous : current
      const cap = Math.max(safeTotal, base.visible)
      return {
        resetKey,
        visible: Math.min(base.visible + safeStep, cap),
      }
    })
  }
  return {
    visibleCount,
    remaining,
    hasMore,
    slice: safeTotal === 0 ? 0 : Math.floor((visibleCount - 1) / safeStep) + 1,
    showMore,
  }
}
