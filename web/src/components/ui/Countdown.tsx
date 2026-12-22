import { Clock3 } from 'lucide-react'

import { formatCountdown } from '../../lib/format'
import { cn } from '../../lib/cn'

export interface CountdownProps {
  /** Target timestamp in the relevant clock (world time for events, real UTC for promos). */
  targetMs: number
  /** Current time in that same clock (owned by the caller; no render-time clock reads). */
  nowMs: number
  className?: string
  prefix?: string
  showIcon?: boolean
  expiredLabel?: string
}

/** Monospace countdown chip. Pure formatting; parent drives `nowMs` updates. */
export function Countdown({
  targetMs,
  nowMs,
  className,
  prefix,
  showIcon = false,
  expiredLabel = 'Ended',
}: CountdownProps) {
  const remaining = targetMs - nowMs
  const expired = remaining <= 0
  return (
    <span
      data-testid="countdown"
      className={cn(
        'num inline-flex items-center gap-1 text-xs tabular-nums',
        expired ? 'text-text3' : 'text-text2',
        className,
      )}
    >
      {showIcon && <Clock3 className="size-3.5" aria-hidden />}
      {prefix && <span className="font-body text-[11px] text-text3">{prefix}</span>}
      {expired ? expiredLabel : formatCountdown(remaining)}
    </span>
  )
}
