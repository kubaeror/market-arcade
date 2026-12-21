import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { CheckCircle2, ShoppingCart, Trash2 } from 'lucide-react'
import { useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError } from '../../api/client'
import { vaultApi } from '../../api/endpoints'
import type { CheckoutResultResponse, CheckoutPreviewResponse } from '../../api/types'
import { useVaultCart } from '../../context/VaultCartContext'
import { useMe } from '../../hooks/queries'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import {
  buildCheckoutRequest,
  checkoutLinesSignature,
  matchCartLinesToPreview,
  previewNeedsConflictReview,
  remainingAfterCents,
} from '../../lib/vaultCart'
import { Button } from '../ui/Button'
import { Drawer } from '../ui/Drawer'
import { EmptyState } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { CartConflictModal, conflictConfirmable } from './CartConflictModal'
import { VaultCartFooter } from './VaultCartFooter'
import { VaultCartLineRow } from './VaultCartLineRow'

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
            <VaultCartFooter
              preview={activePreview}
              previewLoading={previewLoading}
              previewError={previewError}
              checkoutError={checkoutError}
              balanceCents={balanceCents}
              displayTotal={displayTotal}
              remaining={remaining}
              conflictReview={conflictReview}
              checkoutDisabled={checkoutDisabled}
              submitting={submitting}
              onRetryPreview={() => setReloadNonce((value) => value + 1)}
              onCheckout={handleCheckoutClick}
              onOpenRedeem={openRedeem}
              onClose={onClose}
            />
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

            {cart.lines.map((line) => (
              <VaultCartLineRow
                key={line.id}
                line={line}
                match={previewMatches.get(line.id)}
                submitting={submitting}
                onClose={onClose}
                onRemove={() => cart.remove(line.id)}
                onUpdateQty={(value) => cart.updateQty(line.id, value)}
              />
            ))}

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
