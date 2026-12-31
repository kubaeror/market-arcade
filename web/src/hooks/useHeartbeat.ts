import { useEffect } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import { isApiError } from '../api/client'
import { worldApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'

/**
 * Keeps the active session alive (heartbeat expected every 10 s) while the
 * app shell is open. Session loss (idle watchdog, other tab switch, leave)
 * invalidates status/me so the shell returns to the profile picker.
 */
export function useHeartbeat(active: boolean, intervalSeconds = 10): void {
  const queryClient = useQueryClient()

  useEffect(() => {
    if (!active) {
      return
    }
    let cancelled = false
    const beat = async () => {
      try {
        await worldApi.heartbeat()
      } catch (error) {
        if (cancelled) {
          return
        }
        if (
          isApiError(error) &&
          ['no_active_session', 'session_mismatch', 'unauthorized', 'profile_retired'].includes(
            error.code,
          )
        ) {
          queryClient.removeQueries({ queryKey: queryKeys.me })
          void queryClient.invalidateQueries({ queryKey: queryKeys.status })
          void queryClient.invalidateQueries({ queryKey: queryKeys.bootstrap })
          void queryClient.invalidateQueries({ queryKey: queryKeys.profiles })
        }
      }
    }
    void beat()
    const id = window.setInterval(() => void beat(), Math.max(3, intervalSeconds) * 1000)
    return () => {
      cancelled = true
      window.clearInterval(id)
    }
  }, [active, intervalSeconds, queryClient])
}
