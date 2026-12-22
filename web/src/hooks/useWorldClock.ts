import { useEffect, useRef, useState } from 'react'

import { useResetOnChange } from './useResetOnChange'

/**
 * Smoothly interpolates the world clock from the latest server status.
 * The world advances only while a session is active (or catching up at x1)
 * and is resynchronised on every `/api/world/status` / SSE update.
 */
export function useWorldClock(
  worldTimeMs: number | undefined,
  speed: number,
  active: boolean,
  catchingUp: boolean,
): number {
  const [display, setDisplay] = useState<number>(worldTimeMs ?? 0)
  const anchorRef = useRef<{ worldTime: number; localAt: number } | null>(null)

  useResetOnChange(worldTimeMs, () => {
    if (worldTimeMs != null) {
      setDisplay(worldTimeMs)
    }
  })

  useEffect(() => {
    if (worldTimeMs == null) {
      anchorRef.current = null
      return
    }
    anchorRef.current = { worldTime: worldTimeMs, localAt: Date.now() }
    const tick = () => {
      const anchor = anchorRef.current
      if (!anchor) {
        return
      }
      if (active && !catchingUp) {
        const elapsed = Math.max(0, Date.now() - anchor.localAt)
        setDisplay(anchor.worldTime + Math.round(elapsed * speed))
      } else if (catchingUp) {
        const elapsed = Math.max(0, Date.now() - anchor.localAt)
        setDisplay(anchor.worldTime + elapsed)
      } else {
        setDisplay(anchor.worldTime)
      }
    }
    tick()
    const id = window.setInterval(tick, 500)
    return () => window.clearInterval(id)
  }, [worldTimeMs, speed, active, catchingUp])

  return worldTimeMs == null ? 0 : display
}
