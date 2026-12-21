import { Link } from 'react-router-dom'
import { Activity } from 'lucide-react'

import type { VaultIntakeResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { intakeMeta } from '../../lib/vault'
import { Tooltip } from '../ui/Tooltip'
import { QuotaSummaryLine } from './IntakeParts'

const STATE_DOT: Record<string, string> = {
  open: 'bg-profit',
  limited: 'bg-warn',
  full: 'bg-loss',
  reopening: 'bg-info',
}

/** Category intake summary strip + viewer quota line (§7.7, §13.4). */
export function VaultIntakeBar({
  intake,
  worldTimeMs,
}: {
  intake: VaultIntakeResponse | undefined
  worldTimeMs: number
}) {
  if (!intake) {
    return (
      <div className="flex h-[58px] items-center rounded-card border border-line bg-surface/60 px-3 text-xs text-text3">
        Loading Vault intake board…
      </div>
    )
  }

  return (
    <section
      aria-label="Vault intake"
      className="rounded-card border border-line bg-surface/75 px-3 py-2.5"
    >
      <div className="flex flex-col gap-2.5 xl:flex-row xl:items-center">
        <div className="flex shrink-0 items-center gap-2">
          <span className="flex size-7 items-center justify-center rounded-lg border border-lavender/30 bg-lavender/10 text-lavender">
            <Activity className="size-3.5" aria-hidden />
          </span>
          <div className="leading-tight">
            <p className="micro-label text-text3">Vault Intake</p>
            <p className="text-[10px] text-text3">What the house is buying right now</p>
          </div>
        </div>

        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
          {intake.categories.map((category) => {
            const meta = intakeMeta(category.state)
            return (
              <Tooltip
                key={category.category}
                content={
                  <span className="block space-y-1">
                    <span className="block font-semibold">{meta.label}</span>
                    <span className="block">{meta.description}</span>
                    <span className="num block text-[10px] text-text3">
                      {category.units} / {category.max_units} units · {formatUsd(category.fvm_cents)} FVM
                    </span>
                  </span>
                }
              >
                <Link
                  to={`/vault?category=${encodeURIComponent(category.category)}`}
                  className={cn(
                    'inline-flex items-center gap-1.5 rounded-full border px-2 py-1 text-[11px] transition-colors',
                    category.state === 'full'
                      ? 'border-loss/35 bg-loss/8 text-loss hover:bg-loss/12'
                      : category.state === 'limited'
                        ? 'border-warn/30 bg-warn/8 text-warn hover:bg-warn/12'
                        : category.state === 'reopening'
                          ? 'border-info/30 bg-info/8 text-info hover:bg-info/12'
                          : 'border-profit/25 bg-profit/[0.06] text-profit hover:bg-profit/10',
                  )}
                >
                  <span className={cn('size-1.5 rounded-full', STATE_DOT[category.state] ?? 'bg-text3')} aria-hidden />
                  <span className="font-medium">{category.name}</span>
                  <span className="opacity-80">{meta.shortLabel}</span>
                </Link>
              </Tooltip>
            )
          })}
        </div>
      </div>
      <QuotaSummaryLine
        quota={intake.user_quota}
        resetAtMs={intake.quota_reset_at_ms}
        worldTimeMs={worldTimeMs}
        className="mt-2.5"
      />
    </section>
  )
}
