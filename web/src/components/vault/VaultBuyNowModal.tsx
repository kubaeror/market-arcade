import { useCallback, useMemo, useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { AlertTriangle, CheckCircle2, Gift } from 'lucide-react'
import { useQueryClient } from '@tanstack/react-query'

import { formatApiError, isApiError } from '../../api/client'
import { vaultApi } from '../../api/endpoints'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import type { CheckoutPreviewResponse, CheckoutResultResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { checkoutReasonLabel } from '../../lib/enumLabels'
import { itemDisplayName } from '../../lib/skuDisplay'
import { formatSignedUsd, formatUsd, formatWorldTime } from '../../lib/format'
import {
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import {
  buildBuyNowLinesRequest,
  isQuantityLineKind,
  previewNeedsConflictReview,
  remainingAfterCents,
  type BuyNowLineInput,
} from '../../lib/vaultCart'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { conflictConfirmable } from './cartConflict'

export interface BuyNowTargetLine extends BuyNowLineInput {
  variantLine?: string
  name?: string
  bulk?: boolean
}

export interface BuyNowTarget extends BuyNowLineInput {
  name: string
  image?: string
  rarityColor?: string
  variantLine?: string
  /** Floatless bulk unique (quantity line); stackables keep the default label. */
  bulk?: boolean
  /** Multi-line atomic checkout (selected unique offers/stacks); when omitted the target itself is the single line. */
  lines?: BuyNowTargetLine[]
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
  const [reloadNonce, setReloadNonce] = useState(0)
  const [submitting, setSubmitting] = useState(false)
  const [checkoutError, setCheckoutError] = useState<unknown>(null)
  const [staleOffer, setStaleOffer] = useState(false)
  const [success, setSuccess] = useState<CheckoutResultResponse | null>(null)
  const targetKey = target ? JSON.stringify(target) : ''
  const lines = useMemo<BuyNowTargetLine[]>(
    () =>
      target ? (target.lines && target.lines.length > 0 ? target.lines : [target]) : [],
    [target],
  )
  const multi = lines.length > 1
  useResetOnChange(`${open}:${targetKey}:${reloadNonce}`, () => {
    setCheckoutError(null)
    setSuccess(null)
  })
  useResetOnChange(`${open}:${targetKey}`, () => {
    setStaleOffer(false)
  })
  const previewKey = open && target ? `${targetKey}:${reloadNonce}` : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<CheckoutPreviewResponse>(previewKey, () =>
    vaultApi.checkoutPreview(buildBuyNowLinesRequest(lines)),
  )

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
        buildBuyNowLinesRequest(lines, {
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
      setStaleOffer(
        isApiError(error) &&
          (error.code === 'vault_offer_stale' || error.code === 'vault_checkout_conflict'),
      )
      toast.error(
        formatApiError(error),
        'Checkout failed',
      )
      setReloadNonce((value) => value + 1)
    } finally {
      setSubmitting(false)
    }
  }, [confirmable, conflict, lines, preview, queryClient, submitting, target, toast])

  if (!target) {
    return null
  }
  const displayName = itemDisplayName({ name: target.name, sku: target.sku })
  const previewLine = preview?.lines[0]
  const unitPrice = previewLine?.unit_price_cents ?? target.unitPriceCents
  const fallbackTotal = lines.reduce(
    (sum, line) => sum + line.unitPriceCents * (line.instanceId ? 1 : Math.max(1, line.qty)),
    0,
  )
  const total = preview?.total_cents ?? fallbackTotal
  const balance = preview?.balance_cents ?? 0
  const remaining = remainingAfterCents(balance, total)
  const outOfStock = Boolean(preview && preview.lines.some((line) => !line.valid))
  const promoLine = multi
    ? preview?.lines.find((line) => line.promo_id) ?? previewLine
    : previewLine
  const promoText = promoLine?.promo_id
    ? promoAvailabilityText(
        promoLine.promo_available_units ??
          (isQuantityLineKind(promoLine.kind) ? promoLine.available : null),
        promoLine.promo_qty_limit,
      )
    : null
  const promoLabel = promoAvailabilityLabel(promoText, unitPrice)
  const promoHasUnits =
    promoLine?.promo_id != null &&
    (promoLine.promo_available_units ??
      (isQuantityLineKind(promoLine.kind) ? promoLine.available : 0)) > 0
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
            <p className="font-display text-base font-bold text-text" title={displayName}>{displayName}</p>
            <p className="mt-1 text-xs text-text2">{success.message}</p>
          </div>
          <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-left text-xs">
            <div>
              <p className="text-micro tracking-wide text-text3 uppercase">Charged</p>
              <p className="num mt-0.5 font-semibold text-text">{formatUsd(success.total_cents)}</p>
            </div>
            <div>
              <p className="text-micro tracking-wide text-text3 uppercase">Vault Balance after</p>
              <p className="num mt-0.5 font-semibold text-lavender">
                {formatUsd(success.balance_after_cents)}
              </p>
            </div>
            <div className="col-span-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Purchase lock</p>
              <p className="num mt-0.5 text-text2">
                {success.lock_until_ms > success.world_time_ms
                  ? `Locked on Market until ${formatWorldTime(success.lock_until_ms)} — available on Vault/Trade immediately`
                  : 'Locked on Market — available on Vault/Trade immediately'}
              </p>
            </div>
            {success.counterparty_label && success.counterparty_balance_delta_cents != null && (
              <div className="col-span-2" data-testid="buy-now-counterparty-receipt">
                <p className="text-micro tracking-wide text-text3 uppercase">Counterparty credit</p>
                <p className="mt-0.5 text-text2">
                  {success.counterparty_label}{' '}
                  <span className="num text-profit">
                    {formatSignedUsd(success.counterparty_balance_delta_cents)}
                  </span>
                  {success.profile_balance_delta_cents != null && (
                    <> · Your Vault <span className="num">{formatSignedUsd(success.profile_balance_delta_cents)}</span></>
                  )}
                </p>
              </div>
            )}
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
                  background: `radial-gradient(100% 100% at 50% 0%, ${target.rarityColor ?? 'rgb(139 139 139)'}30, var(--color-hero-to) 72%)`,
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
              <p className="line-clamp-2 font-display text-sm font-semibold text-text" title={displayName}>
                {displayName}
              </p>
              <p className="mt-0.5 text-micro text-text3">
                {multi
                  ? `${lines.length} offers selected`
                  : `${target.variantLine ? `${target.variantLine} · ` : ''}${target.qty} unit${
                      target.qty === 1 ? '' : 's'
                    }`}
              </p>
            </div>
            <Badge tone="lavender">
              {multi
                ? `${lines.length} offers`
                : target.instanceId
                  ? 'Unique'
                  : target.bulk
                    ? 'Bulk'
                    : 'Stackable'}
            </Badge>
          </div>

          {previewError != null && (
            <InlineError error={previewError} onRetry={() => setReloadNonce((value) => value + 1)} />
          )}
          {staleOffer && (
            <p
              role="alert"
              data-testid="vault-offer-stale"
              className="rounded-control border border-warn/30 bg-warn/[0.06] px-3 py-2 text-xs text-warn"
            >
              Offer expired or changed — refreshed prices. Review the new offer and confirm again.
            </p>
          )}
          {checkoutError != null && (
            <p role="alert" className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss">
              {formatApiError(checkoutError)}
            </p>
          )}

          {previewLoading && !preview ? (
            <p className="rounded-card border border-line bg-bg/45 p-3 text-xs text-text3">
              Revalidating price and stock…
            </p>
          ) : preview ? (
            <>
              <div className="space-y-1.5 rounded-card border border-line bg-bg/50 p-3 text-xs">
                {multi ? (
                  <>
                    <div className="flex justify-between">
                      <span className="text-text3">Offers</span>
                      <span className="num text-text">{lines.length} selected</span>
                    </div>
                    <div
                      data-testid="buy-now-multi-lines"
                      className="space-y-1 border-y border-line/70 py-1.5 text-micro"
                    >
                      {lines.map((line, index) => (
                        <p
                          key={`${line.instanceId ?? line.sku}:${index}`}
                          className="flex justify-between gap-2"
                        >
                          <span className="min-w-0 truncate text-text2">
                            {line.variantLine || line.name || displayName}
                          </span>
                          <span className="num shrink-0 text-text">
                            {formatUsd(line.unitPriceCents)}
                          </span>
                        </p>
                      ))}
                    </div>
                  </>
                ) : (
                  <div className="flex justify-between">
                    <span className="text-text3">
                      Unit price {previewLine?.promo_id ? '(promo applied)' : ''}
                    </span>
                    <span className="num text-text">{formatUsd(unitPrice)}</span>
                  </div>
                )}
                {promoText && (
                  <div className="flex justify-between gap-2">
                    <span className="text-text3">Promo stock</span>
                    <span
                      className={cn(
                        'num text-right',
                        promoHasUnits ? 'text-text2' : 'text-warn',
                      )}
                      title={promoLabel ?? undefined}
                      aria-label={promoLabel ?? undefined}
                    >
                      {promoText}
                    </span>
                  </div>
                )}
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
                    <ul className="space-y-1 text-micro">
                      {preview.changed_lines.map((change) => {
                        const matchingLine = change.instance_id
                          ? lines.find((line) => line.instanceId === change.instance_id)
                          : undefined
                        const changeName =
                          change.sku === 'total' || !change.sku
                            ? 'Order total'
                            : itemDisplayName({
                                display_name: change.display_name,
                                name: matchingLine?.name ?? target.name,
                                sku: change.sku,
                              })
                        return (
                          <li key={`${change.index}-${change.reason}`}>
                            <span className="font-medium">{changeName}</span> ·{' '}
                            {checkoutReasonLabel(change.reason)}
                            {change.expected_unit_price_cents != null &&
                            change.expected_unit_price_cents !==
                              change.current_unit_price_cents
                              ? ` · ${formatUsd(change.expected_unit_price_cents)} → ${formatUsd(change.current_unit_price_cents)}`
                              : ''}
                          </li>
                        )
                      })}
                    </ul>
                  ) : (
                    <p className="text-micro">
                      The order total is now {formatUsd(preview.total_cents)}.
                    </p>
                  )}
                  <p className="text-micro text-text3">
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
