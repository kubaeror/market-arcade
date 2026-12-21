import { Link } from 'react-router-dom'
import { AlertTriangle, Gift, RefreshCw } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type { CheckoutPreviewResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { Usd } from '../ui/Usd'

/** Cart drawer footer: order summary, balance checks, conflict/checkout CTA. */
export function VaultCartFooter({
  preview,
  previewLoading,
  previewError,
  checkoutError,
  balanceCents,
  displayTotal,
  remaining,
  conflictReview,
  checkoutDisabled,
  submitting,
  onRetryPreview,
  onCheckout,
  onOpenRedeem,
  onClose,
}: {
  preview: CheckoutPreviewResponse | null
  previewLoading: boolean
  previewError: unknown
  checkoutError: unknown
  balanceCents: number
  displayTotal: number
  remaining: number
  conflictReview: boolean
  checkoutDisabled: boolean
  submitting: boolean
  onRetryPreview: () => void
  onCheckout: () => void
  onOpenRedeem: () => void
  onClose: () => void
}) {
  return (
    <div className="space-y-2.5">
      {previewError != null && <InlineError error={previewError} onRetry={onRetryPreview} />}
      {checkoutError != null && (
        <p
          role="alert"
          className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
        >
          {isApiError(checkoutError)
            ? `${checkoutError.code}: ${checkoutError.message}`
            : errorMessage(checkoutError)}
        </p>
      )}
      <div className="space-y-2 rounded-card border border-line bg-canvas/60 px-3 py-3 text-xs">
        <p className="text-[10px] font-semibold tracking-wide text-text3 uppercase">Order summary</p>
        <div className="flex items-center justify-between">
          <span className="text-text2">Vault Balance</span>
          <Usd cents={balanceCents} className="font-semibold text-lavender" />
        </div>
        <div className="flex items-center justify-between">
          <span className="text-text2">Total</span>
          {previewLoading && !preview ? (
            <span className="text-[11px] text-text3">Revalidating…</span>
          ) : (
            <Usd cents={displayTotal} className="text-base font-bold text-white" />
          )}
        </div>
        <div className="flex items-center justify-between border-t border-line pt-2">
          <span className="text-text2">Remaining</span>
          <span
            className={cn('num text-sm font-semibold', remaining < 0 ? 'text-loss' : 'text-mint')}
          >
            {formatUsd(remaining)}
          </span>
        </div>
      </div>

      {preview && !preview.sufficient && (
        <div
          className="space-y-2 rounded-card border border-loss/30 bg-loss/[0.05] p-3 text-xs"
          data-testid="insufficient-balance"
        >
          <p className="flex items-start gap-2 text-loss">
            <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
            <span>
              Vault Balance is short by{' '}
              <span className="num font-semibold">{formatUsd(preview.shortfall_cents)}</span>. Redeem
              a code or sell items to VAULT730 Balance first.
            </span>
          </p>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={onOpenRedeem}
              leftIcon={<Gift className="size-3.5" />}
            >
              Redeem code
            </Button>
            <Link
              to="/inventory"
              onClick={onClose}
              className="inline-flex h-8 items-center rounded-[9px] border border-line bg-raised px-3 text-xs font-medium text-text2 hover:border-purple/50 hover:text-lavender"
            >
              Sell items to VAULT730
            </Link>
          </div>
        </div>
      )}

      {conflictReview && preview && (
        <p className="flex items-start gap-1.5 rounded-lg border border-warn/30 bg-warn/8 px-2.5 py-2 text-[11px] text-warn">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          Prices or stock changed since these items were added. Checkout will show every change and
          ask you to confirm the new total.
        </p>
      )}

      <Button
        variant={conflictReview && !previewLoading ? 'primary' : 'mint'}
        fullWidth
        loading={submitting || previewLoading}
        disabled={checkoutDisabled}
        onClick={onCheckout}
        leftIcon={conflictReview && !previewLoading ? <RefreshCw className="size-4" /> : undefined}
      >
        {previewLoading
          ? 'Revalidating…'
          : conflictReview
            ? 'Review changes'
            : `Checkout · ${formatUsd(displayTotal)}`}
      </Button>
    </div>
  )
}
