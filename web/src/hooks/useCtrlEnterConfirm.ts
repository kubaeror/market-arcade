import { useEffect, useEffectEvent } from 'react'

/**
 * Window-level Ctrl/Cmd+Enter shortcut. Attaches the listener only while
 * `enabled` and always invokes the latest `onConfirm` callback.
 */
export function useCtrlEnterConfirm(
  enabled: boolean,
  onConfirm: () => void | Promise<void>,
): void {
  const confirm = useEffectEvent(() => {
    void onConfirm()
  })
  useEffect(() => {
    if (!enabled) {
      return
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.ctrlKey || event.metaKey) &&
        !event.altKey &&
        event.key === 'Enter'
      ) {
        event.preventDefault()
        confirm()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [enabled])
}
