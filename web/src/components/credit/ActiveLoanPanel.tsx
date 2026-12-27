import { useMemo, useState } from 'react'
import { AlertTriangle, CheckCircle2, Clock3, Wallet } from 'lucide-react'

import type { CreditRepayPreview, CreditSummaryView } from '../../api/types'
import { shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { centsToInput, formatRateBps, formatUsd, formatWorldTime, parseUsdToCents } from '../../lib/format'
import { creditErrorGuidance, formatLtvPercent, ltvTone } from '../../lib/credit'
import { useCreditPreview, useCreditRepay } from '../../hooks/creditQueries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { useToast } from '../ui/ToastContext'
import { CreditErrorNotice } from './CreditErrorNotice'
import { LtvGauge } from './LtvGauge'

type RepayMode = 'partial' | 'full'

export function ActiveLoanPanel({
  summary,
  worldNow,
}: {
  summary: CreditSummaryView
  worldNow: number
}) {
  const loan = summary.loan
  const toast = useToast()
  const previewMutation = useCreditPreview()
  const repayMutation = useCreditRepay()
  const [mode, setMode] = useState<RepayMode>('full')
  const [amountInput, setAmountInput] = useState('')
  const [actionError, setActionError] = useState<unknown>(null)
  const debouncedAmount = useDebouncedValue(amountInput, 260)

  const parsedAmount = useMemo(() => parseUsdToCents(debouncedAmount), [debouncedAmount])
  const partialValid = mode === 'full' || (parsedAmount != null && debouncedAmount.trim() !== '')

  const previewKey =
    loan && partialValid
      ? `${loan.id}:${loan.debt_cents}:${loan.accrued_interest_cents}:${mode}:${mode === 'full' ? 'full' : parsedAmount}`
      : null
  const {
    data: preview,
    error: previewError,
  } = useKeyedAsync<CreditRepayPreview>(previewKey, () => {
    if (!loan || !partialValid) {
      return Promise.resolve(null as unknown as CreditRepayPreview)
    }
    const body = {
      action: 'repay' as const,
      amount_cents: mode === 'full' ? null : parsedAmount,
    }
    return new Promise<CreditRepayPreview>((resolve, reject) => {
      previewMutation.mutate(body, {
        onSuccess: (data) => resolve(data.preview as CreditRepayPreview),
        onError: (err) => reject(err),
      })
    })
  })
  const error = actionError ?? previewError

  if (!loan) {
    return null
  }

  const tone = ltvTone(loan.ltv_bps, summary.rates)
  const graceActive = loan.grace_active && loan.margin_deadline_ms != null
  const graceExpired =
    loan.margin_deadline_ms != null && loan.margin_deadline_ms <= worldNow && !loan.grace_active

  const confirmRepay = () => {
    if (mode === 'partial' && parsedAmount == null) {
      return
    }
    repayMutation.mutate(
      { amount_cents: mode === 'full' ? null : parsedAmount },
      {
        onSuccess: (data) => {
          toast.success(
            data.repaid.loan_closed
              ? `Loan repaid in full (${formatUsd(data.repaid.amount_paid_cents)}). Collateral released.`
              : `Repaid ${formatUsd(data.repaid.amount_paid_cents)}. Payoff remaining ${formatUsd(data.repaid.payoff_after_cents)}.`,
            'Credit repayment',
          )
          setAmountInput('')
          setActionError(null)
          setMode('full')
        },
        onError: (err) => setActionError(err),
      },
    )
  }

  return (
    <div className="space-y-3">
      {(loan.grace_active || graceExpired || tone === 'danger') && (
        <section
          role="alert"
          className={cn(
            'flex flex-wrap items-start gap-3 rounded-panel border px-4 py-3 text-xs',
            tone === 'danger' || graceExpired
              ? 'border-loss/35 bg-loss/8 text-loss'
              : 'border-warn/35 bg-warn/8 text-warn',
          )}
        >
          <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
          <div className="min-w-0 flex-1">
            <p className="font-display text-sm font-semibold">
              {graceExpired
                ? 'Margin call grace expired — liquidation is due on the next tick'
                : loan.grace_active
                  ? 'Margin call active'
                  : 'Loan-to-value above liquidation threshold'}
            </p>
            <p className="mt-0.5 leading-relaxed text-text2">
              {loan.grace_active && loan.margin_deadline_ms != null
                ? `Repay enough to bring LTV below ${formatLtvPercent(loan.margin_call_ltv_bps)} or add collateral before the grace deadline. Collateral cannot be removed during grace.`
                : `LTV ${formatLtvPercent(loan.ltv_bps)} is above the ${formatLtvPercent(loan.liquidation_ltv_bps)} liquidation threshold. The House Liquidation Desk may sell collateral at the next tick.`}
            </p>
          </div>
          {graceActive && loan.margin_deadline_ms != null && (
            <div className="rounded-card border border-current/30 bg-bg/45 px-3 py-1.5 text-right">
              <p className="text-micro tracking-wide uppercase opacity-80">Grace remaining</p>
              <Countdown
                targetMs={loan.margin_deadline_ms}
                nowMs={worldNow}
                showIcon
                className="font-semibold text-current"
              />
            </div>
          )}
        </section>
      )}

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
        <section className="panel-surface overflow-hidden">
          <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div className="flex items-center gap-2.5">
              <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender">
                <Wallet className="size-4" aria-hidden />
              </span>
              <div>
                <h2 className="font-display text-sm font-semibold text-text">Active loan</h2>
                <p className="num text-[11px] text-text3">
                  <span title={loan.id}>Loan {shortRef(loan.id)}</span> · opened {formatWorldTime(loan.opened_at_ms)}
                </p>
              </div>
            </div>
            <Badge tone={tone === 'safe' ? 'profit' : tone === 'warn' ? 'warn' : 'loss'} dot>
              {tone === 'safe' ? 'Healthy' : tone === 'warn' ? 'Margin call' : 'Liquidation risk'}
            </Badge>
          </header>
          <div className="space-y-4 p-4">
            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
              <LoanStat label="Principal" value={formatUsd(loan.principal_cents)} />
              <LoanStat label="Accrued interest" value={formatUsd(loan.accrued_interest_cents)} />
              <LoanStat label="Payoff total" value={formatUsd(loan.debt_cents)} tone="lavender" />
              <LoanStat label="Daily rate" value={`${formatRateBps(loan.daily_rate_bps)} / day`} />
              <LoanStat label="Origination fee paid" value={formatUsd(loan.origination_fee_cents)} />
              <LoanStat label="Collateral value" value={formatUsd(summary.collateral_value_cents)} />
            </div>
            <LtvGauge ltvBps={loan.ltv_bps} rates={summary.rates} />
            <div className="rounded-card border border-line bg-bg/40 p-3 text-[11px] leading-relaxed text-text3">
              Interest accrues on principal + accrued interest from game time; early repayment has
              no penalty. Repaying in full closes the loan and releases all pledged collateral.
              Repayments always come from Vault Balance (available{' '}
              <span className="num text-lavender">{formatUsd(summary.balance_vault_cents)}</span>).
            </div>
          </div>
        </section>

        <section className="panel-surface overflow-hidden">
          <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Repay loan</h2>
              <p className="text-[11px] text-text3">
                Vault Balance source · preview updates automatically
              </p>
            </div>
            <Badge tone="lavender" mono>
              Vault {formatUsd(summary.balance_vault_cents)}
            </Badge>
          </header>
          <div className="space-y-3.5 p-4">
            <div className="flex items-center gap-1.5" role="group" aria-label="Repayment mode">
              {(['full', 'partial'] as const).map((option) => (
                <button
                  key={option}
                  type="button"
                  aria-pressed={mode === option}
                  onClick={() => {
                    setMode(option)
                    setActionError(null)
                    if (option === 'full') {
                      setAmountInput('')
                    }
                  }}
                  className={cn(
                    'rounded-full border px-3 py-1 text-[11px] font-medium capitalize transition-colors',
                    mode === option
                      ? 'border-lavender/40 bg-lavender/12 text-lavender'
                      : 'border-line bg-white/4 text-text2 hover:text-text',
                  )}
                >
                  {option === 'full' ? 'Full payoff' : 'Partial repayment'}
                </button>
              ))}
            </div>

            {mode === 'partial' ? (
              <label className="block">
                <span className="mb-1.5 block text-xs font-medium text-text2">Amount to repay (USD)</span>
                <div className="flex items-center rounded-control border border-line bg-bg/70 focus-within:border-lavender/50">
                  <span className="num pl-3 text-sm text-text3">$</span>
                  <input
                    type="text"
                    inputMode="decimal"
                    value={amountInput}
                    onChange={(event) => {
                      setAmountInput(event.target.value)
                      setActionError(null)
                    }}
                    placeholder={centsToInput(loan.debt_cents)}
                    className="num h-10 w-full bg-transparent px-2 text-sm text-text outline-none placeholder:text-text3"
                  />
                </div>
                {debouncedAmount.trim() !== '' && parsedAmount == null && (
                  <p className="mt-1 text-[11px] text-warn">Enter a positive USD amount with up to 2 decimals.</p>
                )}
              </label>
            ) : (
              <div className="rounded-card border border-line bg-bg/45 px-3 py-2.5 text-xs text-text2">
                Full payoff closes the loan and releases all collateral automatically.
              </div>
            )}

            {preview && (
              <div className="rounded-card border border-line bg-bg/45 p-3 text-xs">
                <dl className="space-y-1.5">
                  <RepayRow label="Payoff before" value={formatUsd(preview.payoff_cents)} />
                  <RepayRow label="Accrued interest" value={formatUsd(preview.accrued_interest_cents)} />
                  <RepayRow label="Amount paid" value={formatUsd(preview.amount_cents)} bold />
                  <RepayRow label="→ Interest portion" value={formatUsd(preview.interest_paid_cents)} />
                  <RepayRow label="→ Principal portion" value={formatUsd(preview.principal_paid_cents)} />
                  <RepayRow label="Payoff after" value={formatUsd(preview.payoff_after_cents)} />
                  <RepayRow label="Vault Balance after" value={formatUsd(preview.balance_after_cents)} />
                </dl>
                <div className="mt-2 flex flex-wrap items-center gap-1.5">
                  {preview.loan_closed && (
                    <Badge tone="profit" className="gap-1">
                      <CheckCircle2 className="size-3" aria-hidden /> Closes loan &amp; releases collateral
                    </Badge>
                  )}
                  {!preview.executable && (
                    <Badge tone="warn" className="gap-1">
                      <Clock3 className="size-3" aria-hidden /> Not executable now
                    </Badge>
                  )}
                  {preview.reason && !preview.executable && (
                    <span className="text-[11px] text-warn">
                      {creditErrorGuidance(preview.reason).guidance}
                    </span>
                  )}
                </div>
              </div>
            )}

            <CreditErrorNotice error={error} />

            <Button
              variant="primary"
              fullWidth
              onClick={confirmRepay}
              disabled={
                !preview ||
                !preview.executable ||
                !partialValid ||
                repayMutation.isPending ||
                previewMutation.isPending
              }
              loading={repayMutation.isPending}
            >
              {mode === 'full'
                ? `Repay full ${preview ? formatUsd(preview.amount_cents) : 'payoff'} from Vault`
                : `Repay ${preview ? formatUsd(preview.amount_cents) : 'partial amount'} from Vault`}
            </Button>
            {preview && !preview.executable && !preview.reason && summary.balance_vault_cents < preview.amount_cents && (
              <p className="text-center text-[11px] text-warn">
                Vault Balance is below the repayment amount. Lower the amount or move value into
                Vault Balance first.
              </p>
            )}
          </div>
        </section>
      </div>
    </div>
  )
}

function LoanStat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'lavender'
}) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-0.5 text-sm font-semibold', tone === 'lavender' ? 'text-lavender' : 'text-text')}>
        {value}
      </p>
    </div>
  )
}

function RepayRow({ label, value, bold = false }: { label: string; value: string; bold?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-text3">{label}</dt>
      <dd className={cn('num', bold ? 'font-semibold text-text' : 'text-text2')}>{value}</dd>
    </div>
  )
}
