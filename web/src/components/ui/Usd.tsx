import { ArrowDownRight, ArrowUpRight, Minus } from 'lucide-react'

import { cn } from '../../lib/cn'
import { formatPercentBps, formatSignedUsd, formatUsd } from '../../lib/format'

/** Monospace USD amount (always cents, tabular numerals). */
export function Usd({
  cents,
  className,
  signed = false,
}: {
  cents: number | null | undefined
  className?: string
  signed?: boolean
}) {
  if (cents == null) {
    return <span className={cn('num text-text3', className)}>—</span>
  }
  return (
    <span className={cn('num', className)}>{signed ? formatSignedUsd(cents) : formatUsd(cents)}</span>
  )
}

/** Signed percentage change in bps with direction icon + text (not color-only). */
export function ChangeBadge({
  bps,
  className,
  compact = false,
  suffix,
}: {
  bps: number | null | undefined
  className?: string
  compact?: boolean
  suffix?: string
}) {
  if (bps == null) {
    return <span className={cn('num text-xs text-text3', className)}>—</span>
  }
  const positive = bps > 0
  const negative = bps < 0
  const tone = positive ? 'text-profit' : negative ? 'text-loss' : 'text-text3'
  const Icon = positive ? ArrowUpRight : negative ? ArrowDownRight : Minus
  return (
    <span className={cn('num inline-flex items-center gap-0.5 text-xs font-medium', tone, className)}>
      <Icon className="size-3" aria-hidden />
      <span>
        {formatPercentBps(bps, { signed: false, decimals: compact ? 1 : 2 })}
        {suffix}
      </span>
      <span className="sr-only">{positive ? 'up' : negative ? 'down' : 'unchanged'}</span>
    </span>
  )
}
