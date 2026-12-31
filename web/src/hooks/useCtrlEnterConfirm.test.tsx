import { act, renderHook } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { useCtrlEnterConfirm } from './useCtrlEnterConfirm'

function pressKey(init: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent('keydown', { cancelable: true, ...init })
  window.dispatchEvent(event)
  return event
}

describe('useCtrlEnterConfirm', () => {
  it('invokes the handler and prevents default for Ctrl+Enter and Meta+Enter', () => {
    const onConfirm = vi.fn()
    renderHook(() => useCtrlEnterConfirm(true, onConfirm))

    let ctrlEvent!: KeyboardEvent
    act(() => {
      ctrlEvent = pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(ctrlEvent.defaultPrevented).toBe(true)
    expect(onConfirm).toHaveBeenCalledTimes(1)

    let metaEvent!: KeyboardEvent
    act(() => {
      metaEvent = pressKey({ key: 'Enter', metaKey: true })
    })
    expect(metaEvent.defaultPrevented).toBe(true)
    expect(onConfirm).toHaveBeenCalledTimes(2)
  })

  it('ignores shortcuts while disabled', () => {
    const onConfirm = vi.fn()
    renderHook(() => useCtrlEnterConfirm(false, onConfirm))

    let event!: KeyboardEvent
    act(() => {
      event = pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(event.defaultPrevented).toBe(false)
    expect(onConfirm).not.toHaveBeenCalled()
  })

  it('ignores Alt+Enter, plain Enter and other keys', () => {
    const onConfirm = vi.fn()
    renderHook(() => useCtrlEnterConfirm(true, onConfirm))

    for (const init of [
      { key: 'Enter', ctrlKey: true, altKey: true },
      { key: 'Enter' },
      { key: 'a', ctrlKey: true },
    ]) {
      let event!: KeyboardEvent
      act(() => {
        event = pressKey(init)
      })
      expect(event.defaultPrevented).toBe(false)
    }
    expect(onConfirm).not.toHaveBeenCalled()
  })

  it('adds/removes the listener as enabled changes and cleans up on unmount', () => {
    const onConfirm = vi.fn()
    const { rerender, unmount } = renderHook(
      ({ enabled }: { enabled: boolean }) => useCtrlEnterConfirm(enabled, onConfirm),
      { initialProps: { enabled: true } },
    )

    act(() => {
      pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(onConfirm).toHaveBeenCalledTimes(1)

    rerender({ enabled: false })
    act(() => {
      pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(onConfirm).toHaveBeenCalledTimes(1)

    rerender({ enabled: true })
    act(() => {
      pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(onConfirm).toHaveBeenCalledTimes(2)

    unmount()
    act(() => {
      pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(onConfirm).toHaveBeenCalledTimes(2)
  })

  it('calls the latest callback without reattaching', () => {
    const first = vi.fn()
    const second = vi.fn()
    const { rerender } = renderHook(
      ({ onConfirm }: { onConfirm: () => void }) => useCtrlEnterConfirm(true, onConfirm),
      { initialProps: { onConfirm: first } },
    )

    act(() => {
      pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(first).toHaveBeenCalledTimes(1)

    rerender({ onConfirm: second })
    act(() => {
      pressKey({ key: 'Enter', ctrlKey: true })
    })
    expect(first).toHaveBeenCalledTimes(1)
    expect(second).toHaveBeenCalledTimes(1)
  })
})
