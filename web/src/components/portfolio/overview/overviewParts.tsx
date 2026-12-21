import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight } from 'lucide-react'

import { cn } from '../../../lib/cn'

export function derivedRoiBps(netWorthCents: number, externalInflowsCents: number): number | null {
  if (externalInflowsCents <= 0) {
    return null
  }
  return Math.round(((netWorthCents - externalInflowsCents) * 10_000) / externalInflowsCents)
}

export function MiniKpi({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'lavender-dim' | 'lavender' | 'loss'
}) {
  return (
    <div className="rounded-card border border-line bg-bg/45 px-3 py-2.5">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-1 text-sm font-semibold',
          tone === 'lavender-dim'
            ? 'text-lavender-dim'
            : tone === 'lavender'
              ? 'text-lavender'
              : tone === 'loss'
                ? 'text-loss'
                : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}

export function KpiCard({
  icon,
  label,
  value,
  caption,
  tone = 'default',
}: {
  icon: ReactNode
  label: string
  value: string
  caption: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <article className="card-surface p-3.5">
      <div className="flex items-start justify-between gap-2">
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
          <p
            className={cn(
              'num mt-1 text-lg font-bold',
              tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
            )}
          >
            {value}
          </p>
        </div>
        <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-text2">
          {icon}
        </span>
      </div>
      <p className="mt-1.5 text-[10px] text-text3">{caption}</p>
    </article>
  )
}

export function BalanceRow({
  label,
  value,
  tone,
  bold = false,
}: {
  label: string
  value: string
  tone?: 'loss'
  bold?: boolean
}) {
  return (
    <div className="flex items-center justify-between gap-2">
      <span className="text-text3">{label}</span>
      <span
        className={cn(
          'num',
          bold ? 'font-semibold text-text' : tone === 'loss' && value !== '$0.00' ? 'text-loss' : 'text-text2',
        )}
      >
        {value}
      </span>
    </div>
  )
}

export function SmallStat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'loss'
}) {
  return (
    <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-0.5 text-xs font-semibold', tone === 'loss' ? 'text-loss' : 'text-text')}>
        {value}
      </p>
    </div>
  )
}

export function ShortcutLink({ to, label, hint }: { to: string; label: string; hint: string }) {
  return (
    <Link
      to={to}
      className="flex items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2 text-xs transition-colors hover:border-lavender-dim/40 hover:bg-lavender-dim/[0.04]"
    >
      <span className="min-w-0">
        <span className="block truncate font-display font-semibold text-text">{label}</span>
        <span className="block truncate text-[10px] text-text3">{hint}</span>
      </span>
      <ArrowRight className="size-3.5 shrink-0 text-text3" aria-hidden />
    </Link>
  )
}
