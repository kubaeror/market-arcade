import { AlertTriangle, CheckCircle2, Clock3, Droplets, TrendingUp } from 'lucide-react'

import type { QuietQuotePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatRateBps, formatUsd } from '../../lib/format'
import {
  exposureDeltaLabel,
  leakRiskIndicator,
  quietArchetypeLabel,
  quietDecisionMeta,
} from '../../lib/quiet'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ProgressBar } from '../ui/ProgressBar'

export interface QuietQuoteSummaryProps {
  preview: QuietQuotePreview
  onApplyCounterTopup?: (cents: number) => void
}

/** Shared quote breakdown for builder, indication flow and confirmations. */
export function QuietQuoteSummary({ preview, onApplyCounterTopup }: QuietQuoteSummaryProps) {
  const decision = quietDecisionMeta(preview.decision)
  const risk = leakRiskIndicator(preview.leak_chance_bps)
  const vaultAfter = preview.profile_vault_balance_cents - preview.profile_required_vault_cents
  const exposureDelta = preview.exposure_after - preview.exposure_before

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <p className="font-display text-xs font-semibold text-text">
            {preview.label} <span className="font-normal text-text3">· {quietArchetypeLabel(preview.archetype)}</span>
          </p>
          <p className="text-micro text-text3">Cipher cut {formatRateBps(preview.cut_bps, 1)} of both sides’ FVM</p>
        </div>
        <Badge tone={decision.tone}>{decision.label}</Badge>
      </div>

      <dl className="space-y-1.5 text-xs">
        <Row
          label={`You give · ${preview.give_pct_bps / 100}% of FVM`}
          value={`${formatUsd(preview.give_value_cents)}`}
          sub={`FVM ${formatUsd(preview.give_fvm_cents)}`}
        />
        <Row
          label={`You receive · ${preview.receive_pct_bps / 100}% of FVM`}
          value={`${formatUsd(preview.receive_value_cents)}`}
          sub={`FVM ${formatUsd(preview.receive_fvm_cents)}`}
        />
        <Row label={`Cipher cut (${formatRateBps(preview.cut_bps, 1)})`} value={formatUsd(preview.cut_cents)} />
        {preview.profile_topup_cents > 0 && (
          <Row label="Your Vault top-up" value={formatUsd(preview.profile_topup_cents)} />
        )}
        {preview.counterparty_topup_cents > 0 && (
          <Row label="Counterparty Vault top-up to you" value={`−${formatUsd(preview.counterparty_topup_cents)}`} />
        )}
        <div className="my-2 border-t border-line" />
        <Row strong label="Vault Balance required (top-up + cut)" value={formatUsd(preview.profile_required_vault_cents)} />
        <Row
          label="Vault Balance after"
          value={formatUsd(vaultAfter)}
          tone={vaultAfter < 0 ? 'loss' : 'default'}
        />
        <Row label="Estimated received cost basis pool" value={formatUsd(preview.cost_basis_pool_cents)} />
      </dl>

      <div className="grid gap-2 sm:grid-cols-2">
        <div className="rounded-card border border-line bg-bg/50 p-2.5">
          <div className="flex items-center justify-between text-micro tracking-wide text-text3 uppercase">
            <span className="flex items-center gap-1">
              <TrendingUp className="size-3" aria-hidden /> Exposure
            </span>
            <span className="num text-text2">
              {preview.exposure_before} → {preview.exposure_after}
            </span>
          </div>
          <p
            className={cn(
              'num mt-1 text-xs font-semibold',
              exposureDelta > 0 ? 'text-warn' : 'text-text2',
            )}
          >
            {exposureDeltaLabel(preview.exposure_before, preview.exposure_after)}
          </p>
          <ProgressBar
            value={Math.min(100, Math.max(0, preview.exposure_after))}
            max={100}
            tone={preview.exposure_after >= 70 ? 'loss' : preview.exposure_after >= 35 ? 'warn' : 'lavender-dim'}
            size="xs"
            className="mt-2"
          />
        </div>
        <div className="rounded-card border border-line bg-bg/50 p-2.5">
          <div className="flex items-center justify-between text-micro tracking-wide text-text3 uppercase">
            <span className="flex items-center gap-1">
              <Droplets className="size-3" aria-hidden /> Leak risk
            </span>
            <Badge tone={risk.tone} className="px-1.5 py-0 text-micro">
              {risk.label} · {risk.percentLabel}
            </Badge>
          </div>
          <ProgressBar
            value={Math.min(100, Math.max(4, preview.leak_chance_bps / 100))}
            max={100}
            tone={risk.tone}
            size="xs"
            className="mt-2"
          />
          <p className="mt-1 text-micro text-text3">
            Leaks emit rumors, Whale Watch or an Exposé after settlement — never a tape print.
          </p>
        </div>
      </div>

      <div className="flex flex-wrap gap-x-4 gap-y-1 text-micro text-text3">
        <span>
          Daily depth limit <span className="num text-text2">{preview.depth_limit_units}</span>/SKU
        </span>
        <span>
          Ticket cap <span className="num text-text2">{preview.ticket_limit_units}</span>/SKU
        </span>
        {preview.penalty_bps > 0 && (
          <span className="text-warn">Leak penalty +{formatRateBps(preview.penalty_bps, 1)}</span>
        )}
      </div>

      {preview.reason && (
        <p className="rounded-control border border-line bg-bg/60 px-3 py-2 text-body-lg leading-relaxed text-text2">
          {preview.reason}
        </p>
      )}

      <div
        className={cn(
          'flex items-start gap-2 rounded-control border px-3 py-2 text-body-lg leading-relaxed',
          decision.tone === 'profit' && 'border-profit/30 bg-profit/8 text-profit',
          decision.tone === 'lavender' && 'border-lavender/30 bg-lavender/8 text-lavender',
          decision.tone === 'loss' && 'border-loss/30 bg-loss/8 text-loss',
        )}
      >
        {decision.tone === 'profit' ? (
          <CheckCircle2 className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        ) : decision.tone === 'lavender' ? (
          <Clock3 className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        ) : (
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        )}
        <div>
          <p className="font-semibold">{decision.label}</p>
          <p className="text-text2">{decision.note}</p>
          {preview.counter_profile_topup_cents != null && preview.counter_profile_topup_cents > 0 && (
            <Button
              size="xs"
              variant="secondary"
              className="mt-1.5"
              onClick={() => onApplyCounterTopup?.(preview.counter_profile_topup_cents ?? 0)}
            >
              Apply counter top-up {formatUsd(preview.counter_profile_topup_cents)}
            </Button>
          )}
        </div>
      </div>
    </div>
  )
}

function Row({
  label,
  value,
  sub,
  strong = false,
  tone = 'default',
}: {
  label: string
  value: string
  sub?: string
  strong?: boolean
  tone?: 'default' | 'loss'
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className={cn('text-body-lg', strong ? 'font-semibold text-text' : 'text-text3')}>
        {label}
        {sub && <span className="ml-1.5 text-micro text-text3">({sub})</span>}
      </dt>
      <dd
        className={cn(
          'num text-right',
          strong ? 'text-sm font-semibold' : 'text-xs',
          tone === 'loss' ? 'text-loss' : strong ? 'text-text' : 'text-text2',
        )}
      >
        {value}
      </dd>
    </div>
  )
}
