import { Activity, CloudOff } from 'lucide-react'

import { cn } from '../../lib/cn'
import type { ConnectionState } from '../../hooks/useEventStream'

export function ConnectionIndicator({
  connection,
  catchingUp,
  compact = false,
}: {
  connection: ConnectionState
  catchingUp: boolean
  compact?: boolean
}) {
  if (catchingUp) {
    return (
      <span
        className="inline-flex items-center gap-1.5 rounded-full border border-warn/30 bg-warn/10 px-2 py-1 text-[11px] font-medium text-warn"
        title="Offline catch-up is running at x1. Writable actions unlock when it finishes."
      >
        <span className="size-1.5 animate-pulse-soft rounded-full bg-warn" aria-hidden />
        {!compact && <span>Catching up</span>}
        <span className="sr-only">Catching up</span>
      </span>
    )
  }
  const meta: Record<ConnectionState, { label: string; dot: string; text: string; title: string }> = {
    connected: {
      label: 'Live',
      dot: 'bg-profit',
      text: 'text-profit',
      title: 'Live server-sent events connected',
    },
    connecting: {
      label: 'Connecting',
      dot: 'bg-purple animate-pulse-soft',
      text: 'text-lavender-dim',
      title: 'Connecting to the live event stream',
    },
    reconnecting: {
      label: 'Reconnecting',
      dot: 'bg-warn animate-pulse-soft',
      text: 'text-warn',
      title: 'Event stream reconnecting — polling world status as fallback',
    },
    polling: {
      label: 'Polling',
      dot: 'bg-info',
      text: 'text-info',
      title: 'Live stream unavailable — polling world status',
    },
  }
  const state = meta[connection]
  return (
    <span
      className={cn('inline-flex items-center gap-1.5 text-[11px] font-medium', state.text)}
      title={state.title}
    >
      {connection === 'connected' ? (
        <Activity className="size-3.5" aria-hidden />
      ) : connection === 'polling' ? (
        <CloudOff className="size-3.5" aria-hidden />
      ) : (
        <span className={cn('size-1.5 rounded-full', state.dot)} aria-hidden />
      )}
      {!compact && <span>{state.label}</span>}
      <span className="sr-only">Connection: {state.label}</span>
    </span>
  )
}
