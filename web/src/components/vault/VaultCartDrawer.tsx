import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { AlertTriangle, CheckCircle2, Gift, RefreshCw, ShoppingCart, Trash2 } from 'lucide-react'
import { useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError } from '../../api/client'
import { vaultApi } from '../../api/endpoints'
import type { CheckoutResultResponse, CheckoutPreviewResponse } from '../../api/types'
import { useVaultCart } from '../../context/VaultCartContext'
import { useMe } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import {
  buildCheckoutRequest,
  checkoutLinesSignature,
  matchCartLinesToPreview,
  previewNeedsConflictReview,
  remainingAfterCents,
} from '../../lib/vaultCart'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Drawer } from '../ui/Drawer'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { EmptyState, InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { Usd } from '../ui/Usd'
import { CartConflictModal, conflictConfirmable } from './CartConflictModal'

/** Global VAULT730 slide-over cart: revalidated totals, conflicts and atomic checkout. */
export function VaultCartDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const cart = useVaultCart()
  const me = useMe(true)
  const queryClient = useQueryClient()
  const toast = useToast()

  const [preview, setPreview] = useState<CheckoutPreviewResponse | null>(null)
  const [previewFor, setPreviewFor] = useState<string | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [reloadNonce, setReloadNonce] = useState(0)
  const [conflictOpen, setConflictOpen] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [checkoutError, setCheckoutError] = useState<unknown>(null)
  const [success, setSuccess] = useState<CheckoutResultResponse | null>(null)
  const requestSeq = useRef(0)

  const linesSignature = useMemo(() => checkoutLinesSignature(cart.lines), [cart.lines])
  const lastLinesSignature = useRef(linesSignature)

  useEffect(() => {
    if (!open) {
      setConflictOpen(false)
      setSuccess(null)
      setCheckoutError(null)
      setPreview(null)
      setPreviewFor(null)
      setPreviewError(null)
      requestSeq.current += 1
    }
  }, [open])

  // Any cart edit invalidates an open conflict dialog and its fresh-preview gate.
  useEffect(() => {
    if (lastLinesSignature.current !== linesSignature) {
      lastLinesSignature.current = linesSignature
      setConflictOpen(false)
      setCheckoutError(null)
    }
  }, [linesSignature])

  useEffect(() => {
    if (!open) {
      return
    }
    if (cart.lines.length === 0) {
      setPreview(null)
      setPreviewFor(null)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    const seq = ++requestSeq.current
    setPreviewLoading(true)
    setPreviewError(null)
    setPreview(null)
    setPreviewFor(null)
    vaultApi
      .checkoutPreview(buildCheckoutRequest(cart.lines))
      .then((data) => {
        if (seq === requestSeq.current) {
          setPreview(data)
          setPreviewFor(linesSignature)
          setPreviewLoading(false)
        }
      })
      .catch((error: unknown) => {
        if (seq === requestSeq.current) {
          setPreview(null)
          setPreviewFor(null)
          setPreviewError(error)
          setPreviewLoading(false)
        }
      })
    // Lines signature captures every request-affecting cart change; avoid rerunning on unrelated renders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, linesSignature, reloadNonce])

  const previewFresh =
    preview != null && previewFor === linesSignature && !previewLoading
  const activePreview = previewFresh ? preview : null
  const previewMatches = useMemo(
    () => matchCartLinesToPreview(cart.lines, activePreview),
    [cart.lines, activePreview],
  )

  const executeCheckout = useCallback(
    async (acceptChanged: boolean) => {
      if (cart.lines.length === 0 || submitting) {
        return
      }
      // Never execute against a preview that is not fresh for the current cart lines.
      if (!preview || previewFor !== linesSignature || previewLoading) {
        return
      }
      setSubmitting(true)
      setCheckoutError(null)
      try {
        const request = buildCheckoutRequest(cart.lines, {
          acceptChanged,
          expectedTotalCents: acceptChanged ? preview.total_cents : undefined,
        })
        const result = await vaultApi.checkout(request)
        setSuccess(result)
        setConflictOpen(false)
        setPreview(null)
        setPreviewFor(null)
        cart.clear()
        toast.success(
          result.message ||
            `${result.item_count} item(s) purchased for ${formatUsd(result.total_cents)}.`,
          'Checkout complete',
        )
        invalidateVaultCommerce(queryClient)
      } catch (error) {
        setConflictOpen(false)
        setPreview(null)
        setPreviewFor(null)
        setCheckoutError(error)
        const code = isApiError(error) ? error.code : 'checkout_failed'
        toast.error(
          isApiError(error) ? `${code}: ${error.message}` : errorMessage(error),
          'Checkout failed',
        )
        setReloadNonce((value) => value + 1)
      } finally {
        setSubmitting(false)
      }
    },
    [cart, linesSignature, preview, previewFor, previewLoading, queryClient, submitting, toast],
  )

  const handleCheckoutClick = () => {
    if (previewLoading) {
      return
    }
    if (!activePreview) {
      setReloadNonce((value) => value + 1)
      return
    }
    if (previewNeedsConflictReview(activePreview)) {
      setConflictOpen(true)
      return
    }
    if (!activePreview.sufficient) {
      return
    }
    void executeCheckout(false)
  }

  const balanceCents = activePreview?.balance_cents ?? me.data?.balances.vault_cents ?? 0
  const displayTotal = activePreview?.total_cents ?? cart.estimatedTotalCents
  const remaining = remainingAfterCents(balanceCents, displayTotal)
  const conflictReview = previewNeedsConflictReview(activePreview)
  const canCheckout = Boolean(
    activePreview && activePreview.all_available && activePreview.sufficient && !previewLoading && !submitting,
  )
  const checkoutDisabled = !activePreview || previewLoading ? true : conflictReview ? false : !canCheckout

  const openRedeem = () => {
    window.dispatchEvent(new CustomEvent('vault:open-redeem'))
  }

  return (
    <>
      <Drawer
        open={open}
        onClose={onClose}
        width="md"
        title={
          <span className="flex items-center gap-2">
            <ShoppingCart className="size-4 text-lavender" aria-hidden /> VAULT730 cart
            <span className="num text-xs text-text3">
              ({cart.totalUnits} unit{cart.totalUnits === 1 ? '' : 's'})
            </span>
          </span>
        }
        subtitle="No reservation — stock and promo prices are revalidated at checkout."
        footer={
          success ? (
            <Button variant="primary" fullWidth onClick={onClose}>
              Continue shopping
            </Button>
          ) : cart.lines.length > 0 ? (
            <div className="space-y-2.5">
              {previewError != null && (
                <InlineError
                  error={previewError}
                  onRetry={() => setReloadNonce((value) => value + 1)}
                />
              )}
              {checkoutError != null && (
                <p role="alert" className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss">
                  {isApiError(checkoutError)
                    ? `${checkoutError.code}: ${checkoutError.message}`
                    : errorMessage(checkoutError)}
                </p>
              )}
              <div className="space-y-2 rounded-card border border-line bg-canvas/60 px-3 py-3 text-xs">
                <p className="text-[10px] font-semibold tracking-wide text-text3 uppercase">
                  Order summary
                </p>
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
                    className={cn(
                      'num text-sm font-semibold',
                      remaining < 0 ? 'text-loss' : 'text-mint',
                    )}
                  >
                    {formatUsd(remaining)}
                  </span>
                </div>
              </div>

              {activePreview && !activePreview.sufficient && (
                <div
                  className="space-y-2 rounded-card border border-loss/30 bg-loss/[0.05] p-3 text-xs"
                  data-testid="insufficient-balance"
                >
                  <p className="flex items-start gap-2 text-loss">
                    <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
                    <span>
                      Vault Balance is short by{' '}
                      <span className="num font-semibold">{formatUsd(activePreview.shortfall_cents)}</span>.
                      Redeem a code or sell items to VAULT730 Balance first.
                    </span>
                  </p>
                  <div className="flex flex-wrap gap-2">
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={openRedeem}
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

              {conflictReview && activePreview && (
                <p className="flex items-start gap-1.5 rounded-lg border border-warn/30 bg-warn/8 px-2.5 py-2 text-[11px] text-warn">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                  Prices or stock changed since these items were added. Checkout will show every
                  change and ask you to confirm the new total.
                </p>
              )}

              <Button
                variant={conflictReview && !previewLoading ? 'primary' : 'mint'}
                fullWidth
                loading={submitting || previewLoading}
                disabled={checkoutDisabled}
                onClick={handleCheckoutClick}
                leftIcon={
                  conflictReview && !previewLoading ? (
                    <RefreshCw className="size-4" />
                  ) : undefined
                }
              >
                {previewLoading
                  ? 'Revalidating…'
                  : conflictReview
                    ? 'Review changes'
                    : `Checkout · ${formatUsd(displayTotal)}`}
              </Button>
            </div>
          ) : null
        }
      >
        {success ? (
          <div className="space-y-4 text-center" data-testid="checkout-success">
            <div className="mx-auto flex size-12 items-center justify-center rounded-full border border-profit/35 bg-profit/10 text-profit">
              <CheckCircle2 className="size-6" aria-hidden />
            </div>
            <div>
              <p className="font-display text-lg font-bold text-text">Purchase complete</p>
              <p className="mt-1 text-xs text-text2">{success.message}</p>
            </div>
            <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-left text-xs">
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Charged</p>
                <p className="num mt-0.5 font-semibold text-text">{formatUsd(success.total_cents)}</p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Balance after</p>
                <p className="num mt-0.5 font-semibold text-lavender">
                  {formatUsd(success.balance_after_cents)}
                </p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Items</p>
                <p className="num mt-0.5 text-text2">{success.item_count}</p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Purchase lock</p>
                <p className="num mt-0.5 text-text2">
                  {success.lock_until_ms > success.world_time_ms
                    ? `Until ${formatWorldTime(success.lock_until_ms)}`
                    : 'Applied'}
                </p>
              </div>
            </div>
            <div className="flex flex-wrap justify-center gap-2">
              <Link
                to="/inventory"
                onClick={onClose}
                className="inline-flex h-10 items-center rounded-control bg-lavender px-4 text-sm font-semibold text-[#100f14] transition-colors hover:bg-white"
              >
                View inventory
              </Link>
              <Button variant="secondary" onClick={onClose}>
                Keep shopping
              </Button>
            </div>
          </div>
        ) : cart.lines.length === 0 ? (
          <EmptyState
            icon={<ShoppingCart className="size-5" />}
            title="Your VAULT730 cart is empty"
            description="Add stackable items, cases, keys or specific unique instances from the storefront. Promo stock is limited and revalidated at checkout."
            action={
              <Link
                to="/vault"
                onClick={onClose}
                className="text-xs font-semibold text-lavender hover:underline"
              >
                Browse VAULT730
              </Link>
            }
          />
        ) : (
          <div className="space-y-2.5">
            <div className="flex items-center justify-between">
              <span className="micro-label text-text3">Cart lines ({cart.lines.length})</span>
              <button
                type="button"
                onClick={() => {
                  cart.clear()
                  setPreview(null)
                  setCheckoutError(null)
                }}
                disabled={submitting}
                className="inline-flex items-center gap-1 text-[11px] text-text3 hover:text-loss disabled:opacity-40"
              >
                <Trash2 className="size-3" aria-hidden /> Clear all
              </button>
            </div>

            {cart.lines.map((line) => {
              const match = previewMatches.get(line.id)
              const previewLine = match?.line
              const changed = match?.change
              const available = previewLine?.available ?? line.stockLimit ?? line.qty
              const unitPrice = previewLine?.unit_price_cents ?? line.unitPriceCents
              const lineTotal = previewLine?.line_total_cents ?? unitPrice * line.qty
              const invalidLine = previewLine ? !previewLine.valid : false
              return (
                <div
                  key={line.id}
                  className={cn(
                    'rounded-card border p-2.5',
                    changed || invalidLine || (previewLine && available < line.qty)
                      ? 'border-warn/35 bg-warn/[0.04]'
                      : 'border-line bg-canvas/45',
                  )}
                  data-testid="vault-cart-line"
                >
                  <div className="flex items-start gap-2.5">
                    <Link
                      to={`/vault/${encodeURIComponent(line.sku)}`}
                      onClick={onClose}
                      className="size-14 shrink-0 overflow-hidden rounded-lg border border-line bg-bg"
                      style={{
                        background: `radial-gradient(100% 100% at 50% 0%, ${line.rarityColor}2c, #16141d 72%)`,
                      }}
                    >
                      <ItemImage image={line.image} alt={line.name} className="size-full p-1" />
                    </Link>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0">
                          <Link
                            to={`/vault/${encodeURIComponent(line.sku)}`}
                            onClick={onClose}
                            className="line-clamp-1 text-xs font-semibold text-text hover:text-lavender"
                            title={line.name}
                          >
                            {line.name}
                          </Link>
                          <p className="mt-0.5 truncate text-[10px] text-text3">
                            {line.kind === 'instance'
                              ? `${line.variantLine || 'Unique instance'} · instance ${line.instanceId?.slice(-6) ?? ''}`
                              : line.variantLine || 'Stackable'}
                          </p>
                        </div>
                        <IconButton
                          label={`Remove ${line.name} from cart`}
                          size="sm"
                          tone="ghost"
                          disabled={submitting}
                          onClick={() => cart.remove(line.id)}
                        >
                          <Trash2 className="size-3.5" />
                        </IconButton>
                      </div>

                      <div className="mt-2 flex flex-wrap items-end justify-between gap-2">
                        <div className="min-w-[120px]">
                          {line.kind === 'stack' ? (
                            <QuantityStepper
                              value={Math.min(line.qty, Math.max(1, available))}
                              min={1}
                              max={Math.max(1, available)}
                              onChange={(value) => cart.updateQty(line.id, value)}
                              label={`Quantity for ${line.name}`}
                              disabled={submitting}
                              quickMax={false}
                            />
                          ) : (
                            <span className="inline-flex items-center rounded-control border border-line bg-bg/60 px-2.5 py-1.5 text-[11px] text-text2">
                              Unique · qty 1
                            </span>
                          )}
                          {line.kind === 'stack' && (
                            <p className="num mt-1 text-[10px] text-text3">
                              {available} available{previewLine?.promo_id ? ' · promo price' : ''}
                            </p>
                          )}
                        </div>
                        <div className="text-right text-[11px]">
                          <p className="num text-text2">
                            {formatUsd(unitPrice)} <span className="text-text3">× {line.qty}</span>
                          </p>
                          <p className="num mt-0.5 text-sm font-semibold text-text">
                            {formatUsd(lineTotal)}
                          </p>
                          {previewLine?.promo_id && (
                            <Badge tone="mint" className="mt-1">
                              Promo applied
                            </Badge>
                          )}
                        </div>
                      </div>

                      {changed && (
                        <p className="mt-1.5 flex items-start gap-1.5 text-[11px] text-warn">
                          <AlertTriangle className="mt-0.5 size-3 shrink-0" aria-hidden />
                          {changed.message}
                        </p>
                      )}
                      {previewLine && !previewLine.valid && !changed && (
                        <p className="mt-1.5 text-[11px] text-loss">
                          {previewLine.reason
                            ? `Unavailable (${previewLine.reason.replace(/_/g, ' ')})`
                            : 'Unavailable at checkout'}
                        </p>
                      )}
                      {previewLine && previewLine.valid && available < line.qty && (
                        <p className="mt-1.5 text-[11px] text-loss">
                          Only {available} left — reduce quantity or return to cart.
                        </p>
                      )}
                    </div>
                  </div>
                </div>
              )
            })}

            {activePreview && !previewLoading && !conflictReview && activePreview.all_available && (
              <p className="text-[11px] text-text3">
                Prices and stock are fresh. Confirm checkout to debit Vault Balance atomically.
              </p>
            )}
          </div>
        )}
      </Drawer>

      <CartConflictModal
        open={conflictOpen && previewFresh && conflictReview}
        preview={activePreview}
        loading={submitting}
        onReturn={() => {
          setConflictOpen(false)
          setReloadNonce((value) => value + 1)
        }}
        onConfirm={() => {
          if (previewFresh && conflictConfirmable(preview)) {
            void executeCheckout(true)
          }
        }}
      />
    </>
  )
}
