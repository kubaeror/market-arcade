import { act, renderHook } from '@testing-library/react'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { useKeyedAsync } from './useKeyedAsync'
import { useResetOnChange } from './useResetOnChange'

describe('useResetOnChange', () => {
  it('runs the reset on mount and again only when the key changes', () => {
    const reset = vi.fn()
    const { rerender, result } = renderHook(
      ({ key }) => {
        const [count, setCount] = useState(0)
        useResetOnChange(key, () => {
          reset(key)
          setCount((value) => value + 1)
        })
        return count
      },
      { initialProps: { key: 'a' } },
    )

    expect(reset).toHaveBeenCalledTimes(1)
    expect(reset).toHaveBeenLastCalledWith('a')
    expect(result.current).toBe(1)

    rerender({ key: 'a' })
    expect(reset).toHaveBeenCalledTimes(1)
    expect(result.current).toBe(1)

    rerender({ key: 'b' })
    expect(reset).toHaveBeenCalledTimes(2)
    expect(reset).toHaveBeenLastCalledWith('b')
    expect(result.current).toBe(2)
  })

  it('cancels a pending keyed request when the key changes or the hook unmounts', async () => {
    const first = deferred<string>()
    const second = deferred<string>()
    const onData = vi.fn()
    const firstLoad = vi.fn(() => first.promise)
    const secondLoad = vi.fn(() => second.promise)

    const { result, rerender, unmount } = renderHook(
      ({ requestKey, load }: { requestKey: string | null; load: (() => Promise<string>) | null }) =>
        useKeyedAsync(requestKey, load, 0, onData),
      { initialProps: { requestKey: 'a' as string | null, load: firstLoad as (() => Promise<string>) | null } },
    )

    expect(result.current.loading).toBe(true)
    expect(result.current.data).toBeNull()

    rerender({ requestKey: 'b', load: secondLoad })
    await act(async () => {
      first.resolve('stale')
      await Promise.resolve()
    })
    expect(result.current.data).toBeNull()
    expect(result.current.loading).toBe(true)

    await act(async () => {
      second.resolve('fresh')
      await Promise.resolve()
    })
    expect(result.current.data).toBe('fresh')
    expect(result.current.loading).toBe(false)
    expect(onData).toHaveBeenCalledWith('fresh')

    rerender({ requestKey: null, load: null })
    expect(result.current.loading).toBe(false)
    expect(result.current.data).toBeNull()
    unmount()
  })

  it('supports debounce delay and surfaces errors', async () => {
    vi.useFakeTimers()
    try {
      const failure = new Error('preview failed')
      const load = vi.fn(() => Promise.reject(failure))
      const { result } = renderHook(() => useKeyedAsync('k', load, 200))
      expect(load).not.toHaveBeenCalled()
      expect(result.current.loading).toBe(true)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(200)
      })
      expect(load).toHaveBeenCalledTimes(1)
      expect(result.current.loading).toBe(false)
      expect(result.current.error).toBe(failure)
      expect(result.current.data).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })
})

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

