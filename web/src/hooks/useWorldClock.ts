import { useEffect, useState } from 'react'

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
  const [anchor, setAnchor] = useState<{ worldTime: number; localAt: number } | null>(null)

  useEffect(() => {
    if (worldTimeMs == null) {
      return
    }
    setAnchor({ worldTime: worldTimeMs, localAt: Date.now() })
    setDisplay(worldTimeMs)
  }, [worldTimeMs, speed, active, catchingUp])

  useEffect(() => {
    if (!anchor) {
      return
    }
    const tick = () => {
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
  }, [anchor, speed, active, catchingUp])

  return worldTimeMs == null ? 0 : display
}
