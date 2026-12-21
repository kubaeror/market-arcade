import { useWorldStatus } from './queries'
import { useWorldClock } from './useWorldClock'

/** Live world-clock timestamp shared by countdowns and timers. */
export function useWorldNow(): number {
  const { data: status } = useWorldStatus()
  return useWorldClock(
    status?.world_time_ms,
    status?.speed ?? 1,
    Boolean(status?.active_session),
    Boolean(status?.catching_up),
  )
}
