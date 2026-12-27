import { act, renderHook } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { useIncrementalWindow } from './useIncrementalWindow'

describe('useIncrementalWindow', () => {
  it('windows large lists incrementally with bounded steps and exposes remaining count', () => {
    const { result, rerender } = renderHook(
      ({ total, resetKey }) =>
        useIncrementalWindow({ total, step: 5, initial: 5, resetKey }),
      { initialProps: { total: 23, resetKey: 'bids' } },
    )
    expect(result.current.visibleCount).toBe(5)
    expect(result.current.remaining).toBe(18)
    expect(result.current.hasMore).toBe(true)
    expect(result.current.slice).toBe(1)

    act(() => result.current.showMore())
    expect(result.current.visibleCount).toBe(10)
    expect(result.current.slice).toBe(2)
    expect(result.current.remaining).toBe(13)

    act(() => {
      result.current.showMore()
      result.current.showMore()
      result.current.showMore()
    })
    expect(result.current.visibleCount).toBe(23)
    expect(result.current.hasMore).toBe(false)
    expect(result.current.remaining).toBe(0)

    // Reset key resets back to the first window.
    rerender({ total: 23, resetKey: 'asks' })
    expect(result.current.visibleCount).toBe(5)
    expect(result.current.hasMore).toBe(true)
  })

  it('handles empty lists and invalid window settings defensively', () => {
    const { result } = renderHook(() =>
      useIncrementalWindow({ total: 0, step: 0, initial: -3, resetKey: 'empty' }),
    )
    expect(result.current.visibleCount).toBe(1)
    expect(result.current.hasMore).toBe(false)
    expect(result.current.remaining).toBe(0)
    expect(result.current.slice).toBe(1)
  })
})
