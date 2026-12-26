import type { ShopTradePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  isShopRevalidatable,
  shopCardIssueReason,
  shopChangeText,
  shopConflictChanges,
  shopErrorDetails,
  shopGiveLineLabel,
  shopInsufficientFundsWarning,
  shopNoPayoutWarning,
  shopPreviewWarnings,
  shopReceiveLineLabel,
} from '../../lib/shop'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Countdown } from '../ui/Countdown'

function SummaryRow({
  label,
  value,
  strong,
  testId,
}: {
  label: string
  value: string
  strong?: boolean
  testId?: string
}) {
  return (
    <div className="flex items-center justify-between gap-4 text-xs">
      <span className="text-text3">{label}</span>
      <span
        data-testid={testId}
        className={cn('num font-medium text-text', strong && 'font-bold text-white')}
      >
        {value}
      </span>
    </div>
  )
}

export interface ShopConfirmDialogProps {
  open: boolean
  preview: ShopTradePreview | null
  previewLoading?: boolean
  submitError: unknown
  loading: boolean
  canSubmit: boolean
  worldTimeMs: number
  onClose: () => void
  onConfirm: () => void
  onRevalidate: () => void
  nameForLine?: (line: { sku: string; instance_id?: string | null }) => string
  nameForSku?: (sku: string) => string | undefined
}

export function ShopConfirmDialog({
  open,
  preview,
  previewLoading = false,
  submitError,
  loading,
  canSubmit,
  worldTimeMs,
  onClose,
  onConfirm,
  onRevalidate,
  nameForLine,
  nameForSku,
}: ShopConfirmDialogProps) {
  const errorDetails = submitError != null ? shopErrorDetails(submitError) : null
  const errorChanges = shopConflictChanges(submitError)
  const changedLines = preview?.changed_lines?.length ? preview.changed_lines : errorChanges
  const revalidatable = isShopRevalidatable(preview)
  const noPayout = shopNoPayoutWarning(preview)
  const insufficientFunds = shopInsufficientFundsWarning(preview)
  const warnings = shopPreviewWarnings(preview).filter(
    (warning) => warning !== noPayout && warning !== insufficientFunds && !isShopRevalidateWarning(warning),
  )
  const resolvedLineName = (
    line: { sku: string; instance_id?: string | null },
    fallback: () => string,
  ) =>
    nameForLine?.(line) ??
    (() => {
      const mapped = nameForSku?.(line.sku)
      return mapped ? itemDisplayName({ name: mapped, sku: line.sku }) : fallback()
    })()

  return (
    <ConfirmDialog
      open={open}
      onClose={() => {
        if (!loading) {
          onClose()
        }
      }}
      title="Confirm VAULT730 Shop trade?"
      description="Shop trades settle immediately and atomically. Vault Balance covers the top-up; Market Balance is never used."
      confirmLabel="Confirm shop trade"
      variant="primary"
      loading={loading}
      disabled={!canSubmit || !preview}
      onConfirm={onConfirm}
    >
      <div className="space-y-3" data-testid="shop-confirm-dialog">
        {errorDetails && (
          <div
            role="alert"
            data-testid="shop-submit-error"
            data-error-code={errorDetails.code ?? undefined}
            className="space-y-1 rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg leading-relaxed text-loss"
          >
            <p className="font-semibold">{errorDetails.title}</p>
            <p>{errorDetails.message}</p>
          </div>
        )}

        {!preview && previewLoading && (
          <p role="status" className="text-body-lg text-text3">
            Refreshing the shop quote…
          </p>
        )}

        {changedLines.length > 0 && (
          <div
            role="alert"
            data-testid="shop-confirm-changed-lines"
            className="space-y-1 rounded-control border border-warn/35 bg-warn/10 px-3 py-2 text-body-lg leading-relaxed text-warn"
          >
            <p className="font-semibold">Updated quote requires confirmation</p>
            <ul className="list-disc space-y-0.5 pl-4">
              {changedLines.map((change, index) => (
                <li key={`${change.reason}:${change.index}:${change.sku}:${index}`}>
                  {shopChangeText(change, nameForSku)}
                </li>
              ))}
            </ul>
            {revalidatable && (
              <Button
                variant="secondary"
                size="xs"
                data-testid="shop-confirm-revalidate"
                onClick={onRevalidate}
              >
                Accept updated prices
              </Button>
            )}
          </div>
        )}

        {preview && (
          <>
            {noPayout && (
              <p
                role="alert"
                data-testid="shop-confirm-no-payout"
                className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg leading-relaxed text-loss"
              >
                {noPayout}
              </p>
            )}
            {insufficientFunds && (
              <p
                role="alert"
                data-testid="shop-confirm-insufficient-funds"
                className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg leading-relaxed text-loss"
              >
                {insufficientFunds}
              </p>
            )}
            {warnings.length > 0 && (
              <ul
                role="alert"
                className="space-y-1 rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg leading-relaxed text-loss"
              >
                {warnings.map((warning) => (
                  <li key={warning}>{warning}</li>
                ))}
              </ul>
            )}

            <section aria-label="Give items">
              <h3 className="text-micro font-semibold tracking-wide text-text3 uppercase">
                Give items ({formatQty(preview.give_item_count)})
              </h3>
              <ul className="mt-1 space-y-1" data-testid="shop-confirm-give-items">
                {preview.give_lines.map((line) => (
                  <li
                    key={`${line.index}:${line.instance_id ?? line.sku}`}
                    className="rounded-control border border-line bg-bg/40 px-3 py-2 text-xs"
                  >
                    <div className="flex items-start justify-between gap-2">
                      <span className="min-w-0">
                        <span className="block truncate font-medium text-text">
                          {resolvedLineName(line, () => shopGiveLineLabel(line))}
                        </span>
                        <span className="num text-micro text-text3">
                          ×{formatQty(line.qty)} · {formatUsd(line.unit_value_cents)} each ·
                          FVM {formatUsd(line.unit_fvm_cents)}
                        </span>
                        {line.promo_purchase && (
                          <span className="block text-micro text-warn">
                            Promo purchase · A-1 guard cap{' '}
                            {formatUsd(line.promo_guard_cap_cents ?? 0)}
                          </span>
                        )}
                      </span>
                      <span className="num shrink-0 font-semibold text-text">
                        {formatUsd(line.line_value_cents)}
                      </span>
                    </div>
                  </li>
                ))}
              </ul>
            </section>

            <section aria-label="Receive shop items">
              <h3 className="text-micro font-semibold tracking-wide text-text3 uppercase">
                Receive shop items ({formatQty(preview.receive_item_count)})
              </h3>
              <ul className="mt-1 space-y-1" data-testid="shop-confirm-receive-items">
                {preview.receive_lines.map((line) => (
                  <li
                    key={`${line.index}:${line.kind}:${line.instance_id ?? line.sku}`}
                    data-kind={line.kind}
                    data-testid="shop-confirm-receive-line"
                    className={cn(
                      'rounded-control border px-3 py-2 text-xs',
                      line.valid ? 'border-line bg-bg/40' : 'border-loss/40 bg-loss/8',
                    )}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <span className="min-w-0">
                        <span className="block truncate font-medium text-text">
                          {resolvedLineName(line, () => shopReceiveLineLabel(line))}
                        </span>
                        <span className="num text-micro text-text3">
                          ×{formatQty(line.qty)} · {formatUsd(line.unit_price_cents)} each
                          {line.normal_unit_price_cents > line.unit_price_cents
                            ? ` (normal ${formatUsd(line.normal_unit_price_cents)})`
                            : ''}
                        </span>
                        {line.promo_savings_cents > 0 && (
                          <span className="num block text-micro text-mint">
                            Promo savings {formatUsd(line.promo_savings_cents)}
                          </span>
                        )}
                        {line.promo_end_at_ms != null && (
                          <span className="num block text-micro text-lavender">
                            <Countdown
                              targetMs={line.promo_end_at_ms}
                              nowMs={worldTimeMs}
                              prefix="promo ends"
                            />
                          </span>
                        )}
                        {!line.valid && line.reason && (
                          <span className="block text-micro text-warn">
                            {shopCardIssueReason(line.reason)}
                          </span>
                        )}
                      </span>
                      <span className="num shrink-0 font-semibold text-text">
                        {formatUsd(line.line_total_cents)}
                      </span>
                    </div>
                  </li>
                ))}
              </ul>
            </section>

            <section aria-label="Trade summary" className="space-y-1.5 border-t border-line pt-2.5">
              <SummaryRow
                label="Give value (TradeDesk 83% FVM)"
                value={formatUsd(preview.give_value_cents)}
              />
              <SummaryRow
                label="Receive value"
                value={formatUsd(preview.receive_value_cents)}
              />
              <SummaryRow
                label="Promo savings"
                value={formatUsd(preview.promo_savings_cents)}
              />
              <SummaryRow
                label="Required Vault top-up"
                value={formatUsd(preview.required_topup_cents)}
                testId="shop-confirm-required-topup"
              />
              <SummaryRow
                label="Vault Balance before"
                value={formatUsd(preview.wallet_vault_cents)}
              />
              <SummaryRow
                label="Vault Balance after"
                value={formatUsd(preview.vault_balance_after_cents)}
                strong
                testId="shop-confirm-balance-after"
              />
              {preview.shortfall_cents > 0 && (
                <SummaryRow
                  label="Shortfall"
                  value={formatUsd(preview.shortfall_cents)}
                  testId="shop-confirm-shortfall"
                />
              )}
              {preview.give_exceeds_receive && (
                <SummaryRow
                  label="Excess give value (not paid out)"
                  value={formatUsd(preview.excess_give_value_cents)}
                />
              )}
            </section>
          </>
        )}
      </div>
    </ConfirmDialog>
  )
}

function isShopRevalidateWarning(warning: string): boolean {
  return warning.startsWith('Prices or totals changed since your last preview')
}
