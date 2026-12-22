import { Gauge, Timer } from 'lucide-react'

import type { QuotaSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatCountdown, formatUsd } from '../../lib/format'
import { intakeMeta, quotaRemainingUnits, quotaRemainingValueCents } from '../../lib/vault'
import { Badge, type BadgeTone } from '../ui/Badge'
import { Tooltip } from '../ui/Tooltip'

export function IntakeStateBadge({
  state,
  scope = 'SKU',
  className,
}: {
  state: string | null | undefined
  scope?: 'SKU' | 'Category'
  className?: string
}) {
  const meta = intakeMeta(state)
  return (
    <Tooltip content={meta.description}>
      <Badge tone={meta.tone as BadgeTone} className={className}>
        <span className="text-[10px] tracking-wide uppercase opacity-75">{scope}</span>
        {meta.label}
      </Badge>
    </Tooltip>
  )
}

export function StockCapsMeter({
  stock,
  softCap,
  hardCap,
  className,
}: {
  stock: number
  softCap: number
  hardCap: number
  className?: string
}) {
  const max = Math.max(1, hardCap)
  const pct = Math.min(100, Math.max(0, (stock / max) * 100))
  const softPct = Math.min(100, Math.max(0, (softCap / max) * 100))
  const tone = stock >= hardCap ? 'bg-loss' : stock >= softCap ? 'bg-warn' : 'bg-profit'
  return (
    <div className={cn('space-y-1', className)}>
      <div className="flex items-center justify-between gap-2 text-[10px] text-text3">
        <span className="inline-flex items-center gap-1">
          <Gauge className="size-3" aria-hidden /> Stock vs caps
        </span>
        <span className="num">
          <span className="text-text2">{stock}</span> in stock · soft {softCap} · hard {hardCap}
        </span>
      </div>
      <div
        role="meter"
        aria-label="Vault stock vs caps"
        aria-valuemin={0}
        aria-valuemax={max}
        aria-valuenow={Math.min(stock, max)}
        aria-valuetext={`${stock} of hard cap ${hardCap} (soft cap ${softCap})`}
        className="relative h-2 overflow-hidden rounded-full bg-white/8"
      >
        <div className={cn('h-full rounded-full transition-[width] duration-300', tone)} style={{ width: `${pct}%` }} />
        <span
          aria-hidden
          className="absolute inset-y-0 w-px bg-white/60"
          style={{ left: `${softPct}%` }}
        />
      </div>
    </div>
  )
}

export function QuotaSummaryLine({
  quota,
  resetAtMs,
  worldTimeMs,
  className,
}: {
  quota: QuotaSummary | null | undefined
  resetAtMs: number | null | undefined
  worldTimeMs: number
  className?: string
}) {
  if (!quota) {
    return (
      <p className={cn('text-[11px] text-text3', className)}>
        Sign in to an active profile to see your daily Vault intake quota.
      </p>
    )
  }
  const remainingUnits = quotaRemainingUnits(quota)
  const remainingValue = quotaRemainingValueCents(quota)
  const resetTarget = resetAtMs ?? quota.reset_at_ms
  return (
    <div
      className={cn(
        'flex flex-wrap items-center gap-x-4 gap-y-1 rounded-control border border-line bg-bg/45 px-3 py-2 text-[11px]',
        className,
      )}
    >
      <span className="micro-label text-text3">Your quota</span>
      <span className="num text-text2">
        <span className="font-semibold text-text">{remainingUnits}</span> of{' '}
        {quota.limit_units} units left
      </span>
      <span className="num text-text2">
        <span className="font-semibold text-text">{formatUsd(remainingValue)}</span> of{' '}
        {formatUsd(quota.limit_value_cents)} value left
      </span>
      <span className="num text-text3">
        Used {quota.used_units} units · per-SKU cap {quota.per_sku_limit_units}
      </span>
      {quota.mina_bonus_bps > 0 && (
        <Badge tone="lavender">Mina priority +{(quota.mina_bonus_bps / 100).toFixed(0)}%</Badge>
      )}
      <span className="num ml-auto inline-flex items-center gap-1 text-text3" data-testid="countdown">
        <Timer className="size-3" aria-hidden />
        {resetTarget != null && resetTarget > worldTimeMs
          ? `Resets in ${formatCountdown(resetTarget - worldTimeMs)}`
          : 'Quota window clear'}
      </span>
    </div>
  )
}
