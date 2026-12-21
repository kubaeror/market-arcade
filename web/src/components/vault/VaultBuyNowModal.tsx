import { useCallback, useEffect, useRef, useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { AlertTriangle, CheckCircle2, Gift } from 'lucide-react'
import { useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError } from '../../api/client'
import { vaultApi } from '../../api/endpoints'
import type { CheckoutPreviewResponse, CheckoutResultResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import {
  buildBuyNowRequest,
  previewNeedsConflictReview,
  remainingAfterCents,
  type BuyNowLineInput,
} from '../../lib/vaultCart'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { conflictConfirmable } from './CartConflictModal'

export interface BuyNowTarget extends BuyNowLineInput {
  name: string
  image?: string
  rarityColor?: string
  variantLine?: string
}

/**
 * Direct Buy-now checkout: previews the exact line server-side, surfaces price
 * changes or insufficient balance, then executes atomically on confirm.
 */
export function VaultBuyNowModal({
  open,
  target,
  onClose,
}: {
  open: boolean
  target: BuyNowTarget | null
  onClose: () => void
}) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const toast = useToast()
  const [preview, setPreview] = useState<CheckoutPreviewResponse | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [reloadNonce, setReloadNonce] = useState(0)
  const [submitting, setSubmitting] = useState(false)
  const [checkoutError, setCheckoutError] = useState<unknown>(null)
  const [success, setSuccess] = useState<CheckoutResultResponse | null>(null)
  const seqRef = useRef(0)

  useEffect(() => {
    if (!open || !target) {
      setPreview(null)
      setPreviewError(null)
      setCheckoutError(null)
      setSuccess(null)
      setPreviewLoading(false)
      seqRef.current += 1
      return
    }
    const seq = ++seqRef.current
    setPreviewLoading(true)
    setPreviewError(null)
    setCheckoutError(null)
    setSuccess(null)
    vaultApi
      .checkoutPreview(buildBuyNowRequest(target))
      .then((data) => {
        if (seq === seqRef.current) {
          setPreview(data)
          setPreviewLoading(false)
        }
      })
      .catch((error: unknown) => {
        if (seq === seqRef.current) {
          setPreview(null)
          setPreviewError(error)
          setPreviewLoading(false)
        }
      })
  }, [open, target, reloadNonce])

  const conflict = previewNeedsConflictReview(preview)
  const confirmable = Boolean(preview && conflictConfirmable(preview) && preview.sufficient)

  const confirm = useCallback(async () => {
    if (!target || !preview || submitting || !confirmable) {
      return
    }
    setSubmitting(true)
    setCheckoutError(null)
    try {
      const result = await vaultApi.checkout(
        buildBuyNowRequest(target, {
          acceptChanged: conflict,
          expectedTotalCents: conflict ? preview.total_cents : undefined,
        }),
      )
      setSuccess(result)
      toast.success(
        result.message || `Purchased for ${formatUsd(result.total_cents)}.`,
        'Purchase complete',
      )
      invalidateVaultCommerce(queryClient)
    } catch (error) {
      setCheckoutError(error)
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Checkout failed',
      )
      setReloadNonce((value) => value + 1)
    } finally {
      setSubmitting(false)
    }
  }, [confirmable, conflict, preview, queryClient, submitting, target, toast])

  if (!target) {
    return null
  }
  const previewLine = preview?.lines[0]
  const unitPrice = previewLine?.unit_price_cents ?? target.unitPriceCents
  const total = preview?.total_cents ?? target.unitPriceCents * Math.max(1, target.qty)
  const balance = preview?.balance_cents ?? 0
  const remaining = remainingAfterCents(balance, total)
  const outOfStock = Boolean(previewLine && !previewLine.valid)
  const openRedeem = () => window.dispatchEvent(new CustomEvent('vault:open-redeem'))

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={success ? 'Purchase complete' : 'Buy now'}
      description={
        success
          ? undefined
          : 'Direct checkout bypasses the cart. Prices and stock are validated by the server before payment.'
      }
      size="sm"
      footer={
        success ? (
          <>
            <Button variant="secondary" onClick={onClose}>
              Continue shopping
            </Button>
            <Button
              variant="primary"
              onClick={() => {
                onClose()
                navigate('/inventory')
              }}
            >
              View inventory
            </Button>
          </>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={submitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              loading={submitting || (previewLoading && !preview)}
              disabled={!preview || !confirmable || outOfStock || !preview.all_available}
              onClick={() => void confirm()}
            >
              {conflict ? `Confirm new total · ${formatUsd(total)}` : `Confirm purchase · ${formatUsd(total)}`}
            </Button>
          </>
        )
      }
    >
      {success ? (
        <div className="space-y-4 text-center" data-testid="buy-now-success">
          <div className="mx-auto flex size-12 items-center justify-center rounded-full border border-profit/35 bg-profit/10 text-profit">
            <CheckCircle2 className="size-6" aria-hidden />
          </div>
          <div>
            <p className="font-display text-base font-bold text-text">{target.name}</p>
            <p className="mt-1 text-xs text-text2">{success.message}</p>
          </div>
          <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-left text-xs">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Charged</p>
              <p className="num mt-0.5 font-semibold text-text">{formatUsd(success.total_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Vault Balance after</p>
              <p className="num mt-0.5 font-semibold text-lavender">
                {formatUsd(success.balance_after_cents)}
              </p>
            </div>
            <div className="col-span-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Purchase lock</p>
              <p className="num mt-0.5 text-text2">
                {success.lock_until_ms > success.world_time_ms
                  ? `Locked until ${formatWorldTime(success.lock_until_ms)}`
                  : 'Lock applied'}
              </p>
            </div>
          </div>
          <Link
            to="/inventory"
            onClick={onClose}
            className="inline-flex text-xs font-semibold text-lavender hover:underline"
          >
            Open inventory
          </Link>
        </div>
      ) : (
        <div className="space-y-3">
          <div className="flex items-center gap-3 rounded-card border border-line bg-bg/45 p-3">
            {target.image && (
              <span
                className="flex size-14 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                style={{
                  background: `radial-gradient(100% 100% at 50% 0%, ${target.rarityColor ?? '#8b8b8b'}30, #16141d 72%)`,
                }}
              >
                <img
                  src={`/images/${encodeURIComponent(target.image)}`}
                  alt=""
                  className="max-h-full max-w-full object-contain p-1"
                />
              </span>
            )}
            <div className="min-w-0 flex-1">
              <p className="line-clamp-2 font-display text-sm font-semibold text-text">
                {target.name}
              </p>
              <p className="mt-0.5 text-[11px] text-text3">
                {target.variantLine ? `${target.variantLine} · ` : ''}
                {target.qty} unit{target.qty === 1 ? '' : 's'}
              </p>
            </div>
            <Badge tone="lavender">{target.instanceId ? 'Unique' : 'Stackable'}</Badge>
          </div>

          {previewError != null && (
            <InlineError error={previewError} onRetry={() => setReloadNonce((value) => value + 1)} />
          )}
          {checkoutError != null && (
            <p role="alert" className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss">
              {isApiError(checkoutError)
                ? `${checkoutError.code}: ${checkoutError.message}`
                : errorMessage(checkoutError)}
            </p>
          )}

          {previewLoading && !preview ? (
            <p className="rounded-card border border-line bg-bg/45 p-3 text-xs text-text3">
              Revalidating price and stock…
            </p>
          ) : preview ? (
            <>
              <div className="space-y-1.5 rounded-card border border-line bg-bg/50 p-3 text-xs">
                <div className="flex justify-between">
                  <span className="text-text3">
                    Unit price {previewLine?.promo_id ? '(promo applied)' : ''}
                  </span>
                  <span className="num text-text">{formatUsd(unitPrice)}</span>
                </div>
                <div className="flex justify-between">
                  <span className="text-text3">Total</span>
                  <span className="num text-sm font-bold text-text">{formatUsd(total)}</span>
                </div>
                <div className="flex justify-between">
                  <span className="text-text3">Vault Balance</span>
                  <span className="num text-lavender">{formatUsd(balance)}</span>
                </div>
                <div className="flex justify-between border-t border-line pt-1.5">
                  <span className="text-text3">Remaining</span>
                  <span className={cn('num font-semibold', remaining < 0 ? 'text-loss' : 'text-profit')}>
                    {formatUsd(remaining)}
                  </span>
                </div>
              </div>

              {conflict && (
                <div className="space-y-1.5 rounded-card border border-warn/30 bg-warn/[0.05] p-3 text-xs text-warn">
                  <p className="flex items-center gap-1.5 font-semibold">
                    <AlertTriangle className="size-3.5" aria-hidden /> Price or stock changed
                  </p>
                  {preview.changed_lines.length > 0 ? (
                    <ul className="space-y-1 text-[11px]">
                      {preview.changed_lines.map((change) => (
                        <li key={`${change.index}-${change.reason}`}>{change.message}</li>
                      ))}
                    </ul>
                  ) : (
                    <p className="text-[11px]">
                      The order total is now {formatUsd(preview.total_cents)}.
                    </p>
                  )}
                  <p className="text-[11px] text-text3">
                    Confirm the new total to buy at the updated price; nothing was charged yet.
                  </p>
                </div>
              )}

              {!preview.sufficient && (
                <div className="space-y-2 rounded-card border border-loss/30 bg-loss/[0.05] p-3 text-xs text-loss">
                  <p>
                    Vault Balance is short by{' '}
                    <span className="num font-semibold">{formatUsd(preview.shortfall_cents)}</span>.
                  </p>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={openRedeem}
                    leftIcon={<Gift className="size-3.5" />}
                  >
                    Redeem code
                  </Button>
                </div>
              )}

              {outOfStock && (
                <p className="rounded-card border border-loss/30 bg-loss/[0.05] p-3 text-xs text-loss">
                  This line is no longer available in the requested quantity. Close this dialog and
                  pick another item or reduce quantity.
                </p>
              )}
            </>
          ) : null}
        </div>
      )}
    </Modal>
  )
}
