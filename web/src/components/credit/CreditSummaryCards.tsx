import { CreditCard, Gauge, Landmark, Percent } from 'lucide-react'

import type { CreditSummaryView } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatLtvPercent, ltvTone } from '../../lib/credit'
import { formatDuration, formatPercentBps, formatRateBps, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { ProgressBar } from '../ui/ProgressBar'

export function CreditSummaryCards({ summary }: { summary: CreditSummaryView }) {
  const { rates, loan } = summary
  const tone = ltvTone(loan ? summary.ltv_bps : null, rates)
  const riskLabel = !loan ? 'No active loan' : tone === 'safe' ? 'Low risk' : tone === 'warn' ? 'Margin call' : 'Liquidation risk'
  const utilizationPct = formatPercentBps(rates.utilization_bps, { signed: false, decimals: 1 })
  const utilTone = rates.utilization_bps >= rates.utilization_tighten_threshold_bps ? 'warn' : 'lavender-dim'
  return (
    <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
      <article className="card-surface p-3.5">
        <div className="flex items-start justify-between gap-2">
          <div>
            <p className="text-[10px] tracking-wide text-text3 uppercase">Credit limit</p>
            <p className="num mt-1 text-xl font-bold text-text">{formatUsd(summary.credit_limit_cents)}</p>
          </div>
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-lavender">
            <CreditCard className="size-4" aria-hidden />
          </span>
        </div>
        <p className="mt-2 text-[11px] text-text3">
          From {formatUsd(summary.collateral_value_cents)} collateral value · max LTV{' '}
          {formatLtvPercent(rates.effective_max_ltv_bps)}
        </p>
      </article>

      <article className="card-surface p-3.5">
        <div className="flex items-start justify-between gap-2">
          <div>
            <p className="text-[10px] tracking-wide text-text3 uppercase">Available credit</p>
            <p className="num mt-1 text-xl font-bold text-lavender-dim">
              {formatUsd(summary.available_credit_cents)}
            </p>
          </div>
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-lavender-dim">
            <Landmark className="size-4" aria-hidden />
          </span>
        </div>
        <p className="mt-2 text-[11px] text-text3">
          {loan
            ? 'One active loan at a time — repay in full to reopen availability.'
            : `House pool available ${formatUsd(rates.house_available_cents)}`}
        </p>
      </article>

      <article className="card-surface p-3.5">
        <div className="flex items-start justify-between gap-2">
          <div>
            <p className="text-[10px] tracking-wide text-text3 uppercase">House utilization</p>
            <p className="num mt-1 text-xl font-bold text-text">{utilizationPct}</p>
          </div>
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-text2">
            <Gauge className="size-4" aria-hidden />
          </span>
        </div>
        <ProgressBar
          value={Math.min(10_000, rates.utilization_bps)}
          max={10_000}
          tone={utilTone}
          size="sm"
          className="mt-2.5"
        />
        <p className="mt-1.5 text-[11px] text-text3">
          Outstanding {formatUsd(rates.house_outstanding_cents)} of{' '}
          {formatUsd(rates.house_credit_budget_cents)}
        </p>
        {rates.utilization_bps >= rates.utilization_tighten_threshold_bps && (
          <Badge tone="warn" className="mt-1.5">
            Tightened: max LTV −5% · rate +25%
          </Badge>
        )}
      </article>

      <article className="card-surface p-3.5">
        <div className="flex items-start justify-between gap-2">
          <div>
            <p className="text-[10px] tracking-wide text-text3 uppercase">Daily interest</p>
            <p className="num mt-1 text-xl font-bold text-text">
              {formatRateBps(rates.effective_daily_rate_bps)}
            </p>
          </div>
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-info">
            <Percent className="size-4" aria-hidden />
          </span>
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-1.5">
          <Badge tone={tone === 'safe' ? 'profit' : tone === 'warn' ? 'warn' : 'loss'}>
            {riskLabel}
          </Badge>
          {loan && (
            <span className={cn('num text-[11px]', tone === 'danger' ? 'text-loss' : 'text-text2')}>
              LTV {formatLtvPercent(summary.ltv_bps)}
            </span>
          )}
        </div>
        <p className="mt-2 text-[11px] text-text3">
          Base {formatRateBps(rates.base_daily_rate_bps)} · origination fee{' '}
          {formatRateBps(rates.origination_fee_bps)} · grace {formatDuration(rates.grace_period_ms)}
        </p>
      </article>
    </div>
  )
}
