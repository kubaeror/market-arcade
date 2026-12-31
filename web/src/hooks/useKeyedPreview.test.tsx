import { act, renderHook, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { useKeyedPreview } from './useKeyedPreview'

describe('useKeyedPreview', () => {
  it('does not request when requestKey is null', () => {
    const load = vi.fn(() => Promise.resolve('value'))
    const { result } = renderHook(() => useKeyedPreview<string>(null, load))

    expect(load).not.toHaveBeenCalled()
    expect(result.current.data).toBeNull()
    expect(result.current.error).toBeNull()
    expect(result.current.loading).toBe(false)
    expect(result.current.reloadNonce).toBe(0)

    act(() => {
      result.current.reload()
    })
    expect(result.current.reloadNonce).toBe(1)
    expect(load).not.toHaveBeenCalled()

    act(() => {
      result.current.resetReload()
    })
    expect(result.current.reloadNonce).toBe(0)
  })

  it('debounces the request by delayMs', async () => {
    vi.useFakeTimers()
    try {
      const load = vi.fn(() => Promise.resolve('value'))
      const { result } = renderHook(() =>
        useKeyedPreview('key', load, { delayMs: 50 }),
      )

      expect(result.current.loading).toBe(true)
      expect(load).not.toHaveBeenCalled()
      await act(async () => {
        await vi.advanceTimersByTimeAsync(49)
      })
      expect(load).not.toHaveBeenCalled()
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1)
      })
      expect(load).toHaveBeenCalledTimes(1)
      expect(result.current.data).toBe('value')
      expect(result.current.loading).toBe(false)
    } finally {
      vi.useRealTimers()
    }
  })

  it('resets and reloads when the request key changes', async () => {
    const first = deferred<string>()
    const second = deferred<string>()
    type Props = { requestKey: string | null; load: (() => Promise<string>) | null }
    const initialProps: Props = { requestKey: 'a', load: () => first.promise }
    const { result, rerender } = renderHook(
      ({ requestKey, load }: Props) => useKeyedPreview<string>(requestKey, load),
      { initialProps },
    )

    expect(result.current.loading).toBe(true)
    rerender({ requestKey: 'b', load: () => second.promise })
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

    rerender({ requestKey: null, load: null })
    expect(result.current.loading).toBe(false)
    expect(result.current.data).toBeNull()
  })

  it('reload refetches and increments the nonce, resetReload restores it', async () => {
    const load = vi
      .fn<() => Promise<string>>()
      .mockResolvedValueOnce('first')
      .mockResolvedValueOnce('second')
      .mockResolvedValueOnce('third')
    const { result } = renderHook(() => useKeyedPreview('key', load))

    await waitFor(() => expect(result.current.data).toBe('first'))
    await act(async () => {
      result.current.reload()
    })
    expect(result.current.reloadNonce).toBe(1)
    await waitFor(() => expect(result.current.data).toBe('second'))
    expect(load).toHaveBeenCalledTimes(2)

    await act(async () => {
      result.current.resetReload()
    })
    expect(result.current.reloadNonce).toBe(0)
    await waitFor(() => expect(result.current.data).toBe('third'))
    expect(load).toHaveBeenCalledTimes(3)
  })

  it('surfaces errors from the loader', async () => {
    const failure = new Error('preview failed')
    const load = vi.fn(() => Promise.reject(failure))
    const { result } = renderHook(() => useKeyedPreview('key', load))

    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(result.current.error).toBe(failure)
    expect(result.current.data).toBeNull()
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
