import { Coins, Info, ShieldCheck } from 'lucide-react'

import type { CreditBorrowPreview, CreditSummaryView } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  creditErrorGuidance,
  formatLtvPercent,
} from '../../lib/credit'
import { centsToInput, formatRateBps, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { CreditErrorNotice } from './CreditErrorNotice'

export function BorrowPreviewPanel({
  summary,
  selectedCount,
  preview,
  previewLoading,
  borrowPending,
  amountInput,
  onAmountInputChange,
  debouncedAmount,
  parsedAmount,
  hasAmount,
  exceedsMax,
  error,
  canConfirm,
  onConfirm,
}: {
  summary: CreditSummaryView
  selectedCount: number
  preview: CreditBorrowPreview | null
  previewLoading: boolean
  borrowPending: boolean
  amountInput: string
  onAmountInputChange: (value: string) => void
  debouncedAmount: string
  parsedAmount: number | null
  hasAmount: boolean
  exceedsMax: boolean
  error: unknown
  canConfirm: boolean
  onConfirm: () => void
}) {
  const amountValid = amountInput.trim() !== '' && parsedAmount != null
  return (
      <div className="space-y-3 xl:sticky xl:top-[var(--shell-sticky-top)]">
        <section className="panel-surface overflow-hidden">
          <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Borrow</h2>
              <p className="text-[11px] text-text3">One active loan per profile · settled in Vault Balance</p>
            </div>
            <Badge tone="lavender" mono>
              Vault {formatUsd(summary.balance_vault_cents)}
            </Badge>
          </header>
          <div className="space-y-3.5 p-4">
            <div className="rounded-card border border-line bg-bg/40 p-3 text-[11px] leading-relaxed text-text2">
              <p className="flex items-center gap-1.5 font-display text-[11px] font-semibold text-text">
                <ShieldCheck className="size-3.5 text-lavender-dim" aria-hidden /> How Lombard credit works
              </p>
              <p className="mt-1 text-text3">
                Pledge inventory unlocked on Vault/Trade and borrow Vault Balance up to{' '}
                {formatLtvPercent(summary.rates.effective_max_ltv_bps)} of its haircut collateral
                value. Pledged items stay yours and count in net worth, but cannot be sold, listed
                or moved until released. Interest accrues daily; a margin call begins at{' '}
                {formatLtvPercent(summary.rates.margin_call_ltv_bps)} LTV and forced liquidation at{' '}
                {formatLtvPercent(summary.rates.liquidation_ltv_bps)}.
              </p>
            </div>

            <label className="block">
              <span className="mb-1.5 flex items-center justify-between text-xs font-medium text-text2">
                <span>Borrow amount (USD)</span>
                {preview && (
                  <span className="text-[10px] text-text3">
                    Max {formatUsd(preview.max_borrow_cents)}
                  </span>
                )}
              </span>
              <div className="flex items-center rounded-control border border-line bg-bg/70 focus-within:border-lavender/50">
                <span className="num pl-3 text-sm text-text3">$</span>
                <input
                  type="text"
                  inputMode="decimal"
                  value={amountInput}
                  onChange={(event) => {
                    onAmountInputChange(event.target.value)
                  }}
                  placeholder={preview ? centsToInput(preview.max_borrow_cents) : '0.00'}
                  className="num h-10 w-full bg-transparent px-2 text-sm text-text outline-none placeholder:text-text3"
                />
                {preview && preview.max_borrow_cents > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      onAmountInputChange(centsToInput(preview.max_borrow_cents))
                    }}
                    className="pr-3 text-[10px] font-semibold text-lavender uppercase hover:text-text"
                  >
                    Max
                  </button>
                )}
              </div>
              {debouncedAmount.trim() !== '' && parsedAmount == null && (
                <p className="mt-1 text-[11px] text-warn">Enter a positive USD amount with up to 2 decimals.</p>
              )}
              {exceedsMax && preview && (
                <p className="mt-1 text-[11px] text-warn">
                  Amount exceeds the server-computed max borrow of {formatUsd(preview.max_borrow_cents)}.
                </p>
              )}
            </label>

            {selectedCount === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                Select eligible inventory items to see your collateral value, LTV limit and borrow
                preview. No more than {formatLtvPercent(summary.rates.effective_max_ltv_bps)} of
                collateral value can be borrowed.
              </p>
            ) : (
              <div className="space-y-2 rounded-card border border-line bg-bg/45 p-3 text-xs">
                <div className="grid grid-cols-2 gap-x-3 gap-y-2">
                  <BorrowMetric
                    label="Selected FVM"
                    value={preview ? formatUsd(preview.collateral_market_value_cents) : '…'}
                  />
                  <BorrowMetric
                    label="Collateral value"
                    value={preview ? formatUsd(preview.collateral_value_cents) : '…'}
                  />
                  <BorrowMetric
                    label={`Max LTV ${formatLtvPercent(preview?.max_ltv_bps ?? summary.rates.effective_max_ltv_bps)}`}
                    value={preview ? formatUsd(preview.credit_limit_cents) : '…'}
                  />
                  <BorrowMetric
                    label="Max borrow"
                    value={preview ? formatUsd(preview.max_borrow_cents) : '…'}
                    tone="lavender"
                  />
                </div>
                {preview && (
                  <>
                    <div className="h-px bg-line" />
                    {hasAmount ? (
                      <>
                        <dl className="space-y-1.5">
                          <BorrowRow label="Principal" value={formatUsd(preview.principal_cents)} />
                          <BorrowRow label="Origination fee" value={formatUsd(preview.origination_fee_cents)} />
                          <BorrowRow
                            label="Net disbursement to Vault"
                            value={formatUsd(preview.net_disbursement_cents)}
                            bold
                          />
                          <BorrowRow
                            label="Daily interest rate"
                            value={`${formatRateBps(preview.daily_rate_bps)} / day`}
                          />
                          <BorrowRow label="LTV after" value={formatLtvPercent(preview.ltv_bps)} />
                          <BorrowRow
                            label="Vault Balance after"
                            value={formatUsd(preview.balance_after_cents)}
                          />
                        </dl>
                        <div className="flex flex-wrap items-center gap-1.5 pt-1">
                          {preview.executable ? (
                            <Badge tone="profit">Executable</Badge>
                          ) : (
                            <Badge tone="warn">Not executable</Badge>
                          )}
                          {preview.reason && !preview.executable && (
                            <span className="text-[11px] text-warn">
                              {creditErrorGuidance(preview.reason).guidance}
                            </span>
                          )}
                        </div>
                      </>
                    ) : (
                      <p className="text-[11px] leading-relaxed text-text3">
                        Enter a borrow amount up to{' '}
                        <span className="num text-lavender">
                          {formatUsd(preview.max_borrow_cents)}
                        </span>{' '}
                        to preview origination fee, daily interest, LTV after and net disbursement.
                      </p>
                    )}
                  </>
                )}
                {!preview && previewLoading && (
                  <p className="text-[11px] text-text3">Calculating server preview…</p>
                )}
              </div>
            )}

            <CreditErrorNotice error={error} />

            <Button
              variant="primary"
              fullWidth
              onClick={onConfirm}
              disabled={!canConfirm}
              loading={borrowPending}
              leftIcon={<Coins className="size-4" aria-hidden />}
            >
              {amountValid && parsedAmount
                ? `Borrow ${formatUsd(parsedAmount)}`
                : 'Preview & borrow'}
            </Button>
            <p className="flex items-start gap-1.5 text-[10px] leading-relaxed text-text3">
              <Info className="mt-0.5 size-3 shrink-0" aria-hidden />
              Origination fee and daily interest reduce your returns; loan proceeds are Vault
              Balance, not external inflow, and the debt subtracts from net worth. Early repayment
              is free of penalty.
            </p>
          </div>
        </section>
      </div>
  )
}

function BorrowMetric({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'lavender'
}) {
  return (
    <div className="rounded-lg border border-line/70 bg-bg/40 px-2.5 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-0.5 text-xs font-semibold', tone === 'lavender' ? 'text-lavender' : 'text-text')}>
        {value}
      </p>
    </div>
  )
}

function BorrowRow({ label, value, bold = false }: { label: string; value: string; bold?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-text3">{label}</dt>
      <dd className={cn('num', bold ? 'font-semibold text-text' : 'text-text2')}>{value}</dd>
    </div>
  )
}
